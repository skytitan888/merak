// SPDX-License-Identifier: MIT

//! M2S6 端到端测试夹具：一个脚本化的假 ACP agent（真实独立进程、真实 stdio 字节流）。
//!
//! 放在 `src/bin/`（而非 `examples/`）是刻意的：只有 `[[bin]]` 目标会让 Cargo 在集成测试
//! 编译期暴露 `CARGO_BIN_EXE_acp_fake_agent` 环境变量，`tests/acp_e2e_stdio.rs` 据此稳健定位
//! 夹具可执行文件；`examples/` 既不被 `cargo test` 默认构建，也没有等价的路径环境变量。
//! 该夹具只用包内已有的 `serde_json`，不链接 Tauri/lib，Tauri 打包只收主 bin，不会进安装包。
//!
//! 它与生产 `TokioAcpHost` 经 NDJSON（每行一个 JSON-RPC 消息）对话，按 ACP v1 的信封
//! 顺序回演一条完整任务轨迹，使 `tests/acp_e2e_stdio.rs` 无需真实 goose/模型凭据即可
//! 在本机离线验证「握手 → session/new → prompt → sessionUpdate 投影 timeline →
//! 反向权限请求经审批桥裁决 → 收尾」全链路，同时保留真实子进程/真实管道的证据强度
//! （对齐 M1S28 自托管演示、MCP E2E 用真实 node 子进程的范式）。
//!
//! 脚本（收到对应请求后，在写出该请求的 response 前先发通知，贴近真实 agent 的流式时序）：
//! 1. `initialize` → 回 `protocolVersion:1` + 空能力；
//! 2. `session/new` → 回固定 `sessionId`；
//! 3. `session/prompt` → 依次推 ToolCall / Plan / AgentMessageChunk 三个 `sessionUpdate`
//!    通知，再发一条带 id 的反向 `session/request_permission`（模拟硬暂停工具审批），
//!    读到 Merak 回写的裁决响应后，再回 prompt 的 result；
//! 4. stdin EOF → 退出码 0（生产侧 `kill_on_drop`/shutdown 兜底回收）。
//!
//! 刻意只用 `serde_json::Value` 手写信封，不依赖 agent-client-protocol 的 async-std
//! 传输层：夹具要验证的是 Merak 自家 tokio 传输与状态机，而非 SDK 的连接实现。
//!
//! 非 Windows 平台编译为打印跳过提示的 no-op `main`，保三平台 `cargo check --all-targets`
//! 一致绿色（ACP 进程托管首发 Windows，桩平台不在此虚构运行证据）。

#[cfg(windows)]
fn main() {
    use serde_json::{json, Value};
    use std::io::{BufRead, BufReader, Write};

    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    /// 写一行 JSON 并立即 flush，保证对端按行及时读到（真实 CLI 的 NDJSON 行为）。
    fn send(out: &mut impl Write, value: Value) {
        let mut line = serde_json::to_string(&value).expect("fixture message serializes");
        line.push('\n');
        out.write_all(line.as_bytes())
            .expect("fixture writes stdout");
        out.flush().expect("fixture flushes stdout");
    }

    let session_id = "fake-sess-001";
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).expect("fixture reads stdin");
        if read == 0 {
            break; // EOF：宿主关闭 stdin，正常退出。
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            // 坏行不致命：真实 agent 应容错，继续等下一帧。
            Err(_) => continue,
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");

        match method {
            "initialize" => send(
                &mut out,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "protocolVersion": 1, "agentCapabilities": {} }
                }),
            ),
            "session/new" | "session/load" => send(
                &mut out,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "sessionId": session_id, "meta": {} }
                }),
            ),
            "session/prompt" => {
                // 1) 工具调用开始（硬暂停工具名 delete_file，触发 Merak 审批桥）。
                send(
                    &mut out,
                    json!({
                        "jsonrpc": "2.0",
                        "method": "sessionUpdate",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": "tool-1",
                                "title": "删除临时文件",
                                "name": "delete_file",
                                "status": "in_progress",
                                "rawInput": { "path": "./scratch.tmp" }
                            }
                        }
                    }),
                );
                // 2) 执行计划（结构化条目）。
                send(
                    &mut out,
                    json!({
                        "jsonrpc": "2.0",
                        "method": "sessionUpdate",
                        "params": {
                            "sessionId": session_id,
                            "update": {
                                "sessionUpdate": "plan",
                                "entries": [
                                    { "content": "清理临时目录", "priority": "medium", "status": "in_progress" },
                                    { "content": "回报结果", "priority": "medium", "status": "pending" }
                                ]
                            }
                        }
                    }),
                );
                // 3) agent 文本消息分片（两片，验证按 messageId 聚合）。
                for chunk in ["任务", "完成"] {
                    send(
                        &mut out,
                        json!({
                            "jsonrpc": "2.0",
                            "method": "sessionUpdate",
                            "params": {
                                "sessionId": session_id,
                                "update": {
                                    "sessionUpdate": "agent_message_chunk",
                                    "messageId": "msg-1",
                                    "content": { "type": "text", "text": chunk }
                                }
                            }
                        }),
                    );
                }
                // 4) 反向权限请求：带 id，阻塞等 Merak 回写裁决。
                send(
                    &mut out,
                    json!({
                        "jsonrpc": "2.0",
                        "id": 9001,
                        "method": "session/request_permission",
                        "params": {
                            "sessionId": session_id,
                            "toolCall": {
                                "toolCallId": "tool-1",
                                "name": "delete_file",
                                "title": "删除临时文件"
                            },
                            "options": [
                                { "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" },
                                { "optionId": "reject-once", "name": "Reject once", "kind": "reject_once" }
                            ]
                        }
                    }),
                );
                // 读到裁决响应（下一行）。读到 EOF/坏行也继续，避免夹具挂死。
                let mut decision_line = String::new();
                let n = reader
                    .read_line(&mut decision_line)
                    .expect("fixture reads decision");
                if n > 0 {
                    // 不校验裁决内容：Merak 侧断言回写的 optionId；夹具只确保 prompt 能收口。
                    let _decision: Value =
                        serde_json::from_str(decision_line.trim()).unwrap_or(Value::Null);
                }
                // 5) prompt 结果收口。
                send(
                    &mut out,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "stopReason": "end_turn" }
                    }),
                );
            }
            // 未知请求回方法不存在，避免对端等待（与生产状态机的兜底语义对称）。
            other => send(
                &mut out,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("method not found: {other}") }
                }),
            ),
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("acp_fake_agent: ACP process hosting is Windows-first; skipped on this platform");
}
