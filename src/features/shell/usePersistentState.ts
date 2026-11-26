// SPDX-License-Identifier: MIT

import { useCallback, useState } from 'react';

/**
 * localStorage 持久化的单值状态（E2S2 面板宽度/导航折叠态）。
 *
 * 安全降级：隐私模式或 WebView 禁用存储时读写均 try/catch，退化为普通内存 state，
 * 不抛错、不影响布局。存储值经 validate 校验，非法/缺失回退 initial。
 */
export function usePersistentState<T>(
  key: string,
  initial: T,
  validate: (raw: unknown) => raw is T
): [T, (next: T) => void] {
  const readInitial = (): T => {
    try {
      const raw = window.localStorage.getItem(key);
      if (raw === null) return initial;
      const parsed: unknown = JSON.parse(raw);
      return validate(parsed) ? parsed : initial;
    } catch {
      return initial;
    }
  };

  const [value, setValue] = useState<T>(readInitial);

  const update = useCallback(
    (next: T): void => {
      setValue(next);
      try {
        window.localStorage.setItem(key, JSON.stringify(next));
      } catch {
        // 存储不可用：仅保留内存态，静默忽略。
      }
    },
    [key]
  );

  return [value, update];
}
