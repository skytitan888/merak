// E1S1 最小应用壳 + E2S1 dev Style guide 路由（hash 占位，E2S3 换正式路由）。
// 生产构建剔除 style-guide：import.meta.env.DEV 保证路由与 chunk 不进 release。
import { useEffect, useState } from 'react';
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

  return (
    <main className="app-bootstrap">
      <h1>Merak</h1>
      <p>Local-first desktop AI agent workbench — M0 skeleton.</p>
      {import.meta.env.DEV ? (
        <p className="app-bootstrap-hint">
          dev only: open <a href="#/style-guide">#/style-guide</a> for the token guide
        </p>
      ) : null}
    </main>
  );
}
