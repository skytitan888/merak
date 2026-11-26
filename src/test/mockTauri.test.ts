// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import {
  emitTauriEvent,
  getTauriCalls,
  installMockTauriRuntime,
  mockTauriCommand,
  resetMockTauriRuntime,
} from './mockTauri';

// setup.ts 已全局安装替身；这里显式重装以验证安装/复位幂等且不依赖测试顺序。
describe('mockTauri 测试替身契约', () => {
  it('install/reset 后 isTauriRuntime 判据成立且调用记录清空', () => {
    installMockTauriRuntime();
    expect('__TAURI_INTERNALS__' in window).toBe(true);
    mockTauriCommand('ping', () => 'pong');
    resetMockTauriRuntime();
    expect(getTauriCalls('ping')).toHaveLength(0);
  });

  it('invoke 走命令分发并记录入参，未注册命令给可诊断拒绝', async () => {
    resetMockTauriRuntime();
    mockTauriCommand('echo', (args) => ({ echoed: args?.value }));
    expect(window.__TAURI_INTERNALS__).toBeDefined();
    const internals = window.__TAURI_INTERNALS__!;

    await expect(internals.invoke('echo', { value: 7 })).resolves.toEqual({ echoed: 7 });
    expect(getTauriCalls('echo')[0]?.args).toEqual({ value: 7 });
    await expect(internals.invoke('missing')).rejects.toThrow(/no handler registered/);
  });

  it('事件按 Tauri 2 插件链路投递信封，unlisten 后不再收到', async () => {
    resetMockTauriRuntime();
    expect(window.__TAURI_INTERNALS__).toBeDefined();
    const internals = window.__TAURI_INTERNALS__!;
    const received: unknown[] = [];
    const handlerId = internals.transformCallback((msg) => received.push(msg));
    const eventId = (await internals.invoke('plugin:event|listen', {
      event: 'demo-event',
      target: { kind: 'Any' },
      handler: handlerId,
    })) as number;

    emitTauriEvent('demo-event', { ok: true });
    expect(received).toHaveLength(1);
    expect(received[0]).toMatchObject({ id: eventId, event: 'demo-event', payload: { ok: true } });

    await internals.invoke('plugin:event|unlisten', { event: 'demo-event', eventId });
    emitTauriEvent('demo-event', { ok: false });
    expect(received).toHaveLength(1);
  });
});
