// E1S1 最小应用壳：仅证明 React 19 + TS strict + Vite 管线通。
// 三栏 AppShell、路由与功能区从 E2S2/E2S3 起在此挂载。
// 不显式标注返回类型：react-jsx transform 下让 TS 推断 JSX.Element，避免依赖全局 JSX 命名空间。
export function App() {
  return (
    <main className="app-bootstrap">
      <h1>Merak</h1>
      <p>Local-first desktop AI agent workbench — M0 skeleton.</p>
    </main>
  );
}
