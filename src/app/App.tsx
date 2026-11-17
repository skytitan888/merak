// E4S4 主视图 ChatView + E2S1 dev Style guide 路由（hash 占位，E2S3 换正式路由）。
// 生产构建剔除 style-guide：import.meta.env.DEV 保证路由与 chunk 不进 release。
import { useEffect, useState } from 'react';
import { ChatView } from '../features/sessions/ChatView';
import { StyleGuide } from '../features/shell/StyleGuide';
import '../features/shell/style-guide.css';
import './app.css';

function useHashRoute(): string {
  const [hash, setHash] = useState(() => window.location.hash);
  useEffect(() => {
    const onChange = () => setHash(window.location.hash);
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);
  return hash;
}

export function App() {
  const hash = useHashRoute();

  if (import.meta.env.DEV && hash === '#/style-guide') {
    return <StyleGuide />;
  }

  return <ChatView />;
}
