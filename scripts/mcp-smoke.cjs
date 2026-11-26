// SPDX-License-Identifier: MIT

// E5S5 MCP stdio 冒烟（NDJSON 分帧）——社区 MCP server 的免编译秒级连通性/排障脚本。
//
// 关键线协议：MCP TS SDK v2（@modelcontextprotocol/server 2.x）的 stdio transport 已弃用
// LSP 风格 Content-Length 帧，改为每行一个 JSON-RPC 消息（serializeMessage = JSON.stringify + "\n"，
// ReadBuffer.readMessage 按 "\n" 切行后 JSON.parse）。rmcp 3.10 的 JsonRpcMessageCodec 同样按行分帧，
// 两端同构，故 Merak Rust 客户端无需适配层。本脚本用裸 NDJSON 直接验证两个社区 server 的
// initialize 握手 / tools-list 工具发现 / tools-call 结果回灌。
//
// 路径解析（均可被环境变量覆盖，便于 CI 或非默认安装位置）：
//   MERAK_E2E_NODE                node 可执行文件，默认取运行本脚本的 node（process.execPath）
//   MERAK_E2E_FILESYSTEM_ENTRY    server-filesystem 的 dist/index.js
//   MERAK_E2E_EVERYTHING_ENTRY    server-everything 的 dist/index.js
// 默认指向仓库 .toolchain/mcp-servers（由 docs/setup.md §18 的 npm 安装步骤准备）。
//
// 用法：node scripts/mcp-smoke.cjs        （退出码 0=两 server 全通，1=至少一个失败）
'use strict';

const { spawn } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const repoRoot = path.join(__dirname, '..');
const defaultBase = path.join(
  repoRoot,
  '.toolchain',
  'mcp-servers',
  'node_modules',
  '@modelcontextprotocol'
);

const NODE = process.env.MERAK_E2E_NODE || process.execPath;
const FILESYSTEM_ENTRY =
  process.env.MERAK_E2E_FILESYSTEM_ENTRY ||
  path.join(defaultBase, 'server-filesystem', 'dist', 'index.js');
const EVERYTHING_ENTRY =
  process.env.MERAK_E2E_EVERYTHING_ENTRY ||
  path.join(defaultBase, 'server-everything', 'dist', 'index.js');
// filesystem server 启动需要至少一个允许目录，默认用仓内 .toolchain/mcp-sandbox。
const SANDBOX_DIR = path.join(repoRoot, '.toolchain', 'mcp-sandbox');

const SERVERS = [
  { id: 'filesystem', entry: FILESYSTEM_ENTRY, args: [SANDBOX_DIR] },
  { id: 'everything', entry: EVERYTHING_ENTRY, args: [] },
];

function startServer(spec) {
  return new Promise((resolve) => {
    if (!fs.existsSync(spec.entry)) {
      resolve({ id: spec.id, ok: false, error: `entry not found: ${spec.entry}` });
      return;
    }
    const child = spawn(NODE, [spec.entry, ...spec.args], {
      stdio: ['pipe', 'pipe', 'pipe'],
      env: { ...process.env, NODE_USE_ENV_PROXY: '0' },
    });

    let buffer = '';
    let stderr = '';
    const pending = new Map();
    let nextId = 1;

    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      buffer += chunk;
      let nl;
      while ((nl = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, nl).replace(/\r$/, '');
        buffer = buffer.slice(nl + 1);
        if (!line.trim()) continue;
        let msg;
        try {
          msg = JSON.parse(line);
        } catch {
          continue;
        }
        if (msg.id != null && pending.has(msg.id)) {
          const { resolve: r } = pending.get(msg.id);
          pending.delete(msg.id);
          r(msg);
        }
      }
    });
    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (c) => {
      stderr += c;
    });
    child.on('error', (e) => resolve({ id: spec.id, ok: false, error: 'spawn: ' + e.message }));

    function send(method, params) {
      const id = nextId++;
      const payload = { jsonrpc: '2.0', id, method, params: params ?? {} };
      child.stdin.write(JSON.stringify(payload) + '\n');
      return new Promise((res, rej) => {
        pending.set(id, { resolve: res });
        setTimeout(() => rej(new Error(`timeout waiting ${method}`)), 15000);
      });
    }
    function notify(method, params) {
      const payload = { jsonrpc: '2.0', method, params: params ?? {} };
      child.stdin.write(JSON.stringify(payload) + '\n');
    }

    (async () => {
      try {
        // 先试现代版本 2026-07-28，失败逐级回退 legacy 版本（观测 era 协商）。
        let init;
        let usedVersion;
        let lastErr;
        for (const v of ['2026-07-28', '2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05']) {
          try {
            init = await send('initialize', {
              protocolVersion: v,
              capabilities: {},
              clientInfo: { name: 'merak-smoke', version: '0.0.0' },
            });
            usedVersion = v;
            break;
          } catch (e) {
            lastErr = e;
          }
        }
        if (!init) throw lastErr ?? new Error('initialize failed on all versions');
        notify('notifications/initialized', {});
        const tools = await send('tools/list', {});
        const toolList = tools.result?.tools ?? [];

        // 真实 tools/call：每个 server 用一个无/简单参数的工具验证"调用→结果回灌"。
        const callSpec =
          spec.id === 'filesystem'
            ? { name: 'list_allowed_directories', args: {} }
            : { name: 'echo', args: { message: 'merak-e2e-probe' } };
        const call = await send('tools/call', {
          name: callSpec.name,
          arguments: callSpec.args,
        });
        const content = call.result?.content ?? [];
        const callText = content
          .filter((c) => c.type === 'text')
          .map((c) => c.text)
          .join(' ')
          .slice(0, 200);

        child.kill();
        resolve({
          id: spec.id,
          ok: true,
          requestVersion: usedVersion,
          negotiated: init.result?.protocolVersion,
          serverName: init.result?.serverInfo?.name,
          serverVersion: init.result?.serverInfo?.version,
          toolCount: toolList.length,
          tools: toolList.map((t) => t.name),
          call: {
            tool: callSpec.name,
            isError: call.result?.isError === true,
            text: callText,
          },
          stderrHead: stderr.split('\n').filter(Boolean).slice(0, 2).join(' | '),
        });
      } catch (e) {
        child.kill();
        resolve({ id: spec.id, ok: false, error: e.message, stderrHead: stderr.slice(0, 300) });
      }
    })();
  });
}

(async () => {
  const results = [];
  for (const spec of SERVERS) results.push(await startServer(spec));
  for (const r of results) console.log(JSON.stringify(r));
  const allOk = results.every((r) => r.ok && r.toolCount > 0);
  console.log(allOk ? 'SMOKE_RESULT=PASS' : 'SMOKE_RESULT=FAIL');
  process.exit(allOk ? 0 : 1);
})();
