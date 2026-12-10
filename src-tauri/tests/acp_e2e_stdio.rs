// SPDX-License-Identifier: MIT

//! M2S6（门 M2-A）端到端：用 `src/bin/acp_fake_agent.rs` 这个脚本化假 ACP agent
//! （真实独立进程、真实 stdio 字节流）验证 Merak ACP 运行时的完整任务链路：
//!
//! spawn → initialize 握手 → session/new → session/prompt →
//! sessionUpdate 投影 timeline 节点（tool/plan/observation 三类、分片聚合、全局 seq）→
//! 反向 session/request_permission 经审批桥在 DenyAll 下失败关闭（reject-once + 双审计）→
//! 优雅 shutdown。
//!
//! 与 M2S2/S4/S5 的离线单测的区别：那些用内存传输/录制样本驱动纯状态机；本测试跨越
//! 真实子进程与管道（对齐 M1S28 自托管演示、MCP E2E 拉真实 node 子进程的范式），是
//! 「对话→工具审批→时间线」在运行时侧的验收证据，且无需真实 goose/模型凭据，本机离线可跑。
//!
//! 夹具定位：放在 `src/bin/` 的 `acp_fake_agent` 会被 Cargo 编译，集成测试期经
//! `CARGO_BIN_EXE_<name>` 暴露绝对路径，无需外部安装。
//!
//! 平台门控：ACP 进程托管首发 Windows，非 Windows 的 `TokioAcpHost` 是失败关闭桩
//! （恒 `acp.not_supported`）；本测试整体 `cfg(windows)`，保三平台 `cargo test` 一致绿。

#![cfg(windows)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::v1::schema::ContentBlock;

use merak::acp::approval::{AcpPermissionGate, DenyAllAcpPrompter, PermissionService};
use merak::acp::{AgentLaunchSpec, TokioAcpHost};
use merak::core::audit::{AuditFilter, AuditStore, PolicyDecision};
use merak::core::config::ApprovalMode;
use merak::core::eventbus::{DomainEvent, EventBus};
use merak::core::storage::Db;
use merak::core::timeline::{TimelineEmitter, TimelineNode, TimelineNodeKind};

/// 假 ACP agent 夹具可执行文件（Cargo 为集成测试注入的 bin 绝对路径）。
fn fake_agent_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_acp_fake_agent"))
}

/// 收集 EventBus 上的 Timeline 事件，反序列化为节点（保持发射顺序）。
#[derive(Clone, Default)]
struct TimelineCapture {
    nodes: Arc<Mutex<Vec<TimelineNode>>>,
}

impl TimelineCapture {
    fn wire(bus: &Arc<EventBus>) -> Self {
        let capture = TimelineCapture::default();
        let nodes = Arc::clone(&capture.nodes);
        bus.subscribe(move |event| {
            if let DomainEvent::Timeline { node_json, .. } = event {
                let node: TimelineNode =
                    serde_json::from_str(node_json).expect("timeline node_json must parse");
                nodes.lock().expect("capture mutex").push(node);
            }
        });
        capture
    }

    fn snapshot(&self) -> Vec<TimelineNode> {
        self.nodes.lock().expect("capture mutex").clone()
    }

    fn len(&self) -> usize {
        self.nodes.lock().expect("capture mutex").len()
    }
}

/// 轮询等待捕获到至少 `want` 个 timeline 节点（host 的后台读任务异步投影，无公开收口信号）。
/// 超时即 panic 并打印当前节点数，暴露真实卡点而非无限挂起。
async fn wait_for_nodes(capture: &TimelineCapture, want: usize) -> Vec<TimelineNode> {
    let mut ticks = 0u32;
    // 50ms × 200 = 10s 上限，远超本机进程 IPC 的正常时延（毫秒级）。
    while capture.len() < want {
        assert!(
            ticks < 200,
            "timeline node count {} never reached {want}",
            capture.len()
        );
        ticks += 1;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    capture.snapshot()
}

/// 装配一套 DenyAll 失败关闭的 ACP 权限服务（Strict 档 + 独立文件库审计）。
fn deny_all_service(db: &Arc<Db>) -> Arc<PermissionService> {
    let audit = Arc::new(AuditStore::new(Arc::clone(db)));
    let gate = AcpPermissionGate::new(ApprovalMode::Strict, Arc::new(DenyAllAcpPrompter));
    Arc::new(PermissionService::new(gate, audit))
}

/// 探针：测试 harness（未签名）能否派生未签名的假 agent 子进程。
///
/// 本机实测 360 HIPS 会拦截「未签名程序派生未签名 exe」（CreateProcess 返回
/// `拒绝访问 (os error 5)`），而可信父进程（pwsh）或派生已签名程序（node.exe）不受影响。
/// 这是开发机安全软件的环境限制，非 Merak 代码缺陷——真实子进程链路在 CI（无 360）执行。
/// 用与生产一致的 piped stdin 配置实际 spawn 一次：成功则回收（夹具本就阻塞读 stdin），
/// 失败返回 false，调用方据此优雅 skip（对齐 MCP e2e 的环境不满足即跳过纪律，不污染全绿）。
fn can_spawn_unsigned_child() -> bool {
    match std::process::Command::new(fake_agent_bin())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // 已成功创建进程即证明可派生；无需与它对话，直接回收（kill 兜底，夹具在等 stdin）。
            let _ = child.kill();
            let _ = child.wait();
            true
        }
        Err(err) => {
            eprintln!(
                "skip: 测试 harness 无法派生未签名假 agent（{err}）。\
                 本机安全软件（如 360 HIPS）拦截未签名程序间的进程派生；CI 无此限制，链路在 CI 验证。"
            );
            false
        }
    }
}

/// 完整链路：真实假 agent 子进程跑通握手→会话→提示→时间线投影→失败关闭审批→优雅退出。
#[tokio::test]
async fn fake_agent_full_roundtrip_projects_timeline_and_fails_closed_permission() {
    // 环境门：本机安全软件拦截未签名子进程派生时优雅跳过，不计失败。
    if !can_spawn_unsigned_child() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    // 集成测试无法用 cfg(test) 专属的 open_in_memory，走真实文件库（含全部迁移）。
    let db = Arc::new(Db::open(temp.path().join("acp-e2e.db")).expect("file db with migrations"));

    let bus = Arc::new(EventBus::new());
    let capture = TimelineCapture::wire(&bus);
    let emitter = Arc::new(TimelineEmitter::new(Arc::clone(&bus)));
    let service = deny_all_service(&db);

    let spec = AgentLaunchSpec::new("fake-agent", fake_agent_bin().display().to_string());
    let host = TokioAcpHost::spawn(&spec, Some(service), Some(emitter))
        .await
        .expect("fake agent spawns over real stdio");

    // 1) 握手：发 initialize 后等后台读任务把对端响应喂回状态机、置位 Ready。
    host.initialize().await.expect("initialize request sent");
    host.wait_until_ready(Duration::from_secs(5))
        .await
        .expect("initialize handshake reaches Ready");
    // 2) 建立会话（夹具回固定 sessionId fake-sess-001），等响应把会话 id 写入状态机。
    host.new_session(temp.path().to_path_buf())
        .await
        .expect("session/new sent");
    host.wait_for_session(Duration::from_secs(5))
        .await
        .expect("session id established");
    // 3) 发提示；夹具据此推 3 类 sessionUpdate 并发起一次反向权限请求。
    host.prompt(vec![ContentBlock::from("跑一下清理任务")])
        .await
        .expect("session/prompt sent");

    // 4) 等 timeline 投影：tool(1 发射) + plan(1) + observation(2 片，2 次发射) = 4 事件。
    let nodes = wait_for_nodes(&capture, 4).await;

    // 按逻辑节点 id 归并（msg 两片同 id 复 seq，emit 两次）。取该 id 的【最后】一个节点——
    // observation 同节点 upsert 后 detail 累加为终态，find（首个）会拿到只含首片的中间态。
    let tool = nodes
        .iter()
        .rev()
        .find(|n| n.id == "acp:tool:tool-1")
        .expect("tool node");
    let plan = nodes
        .iter()
        .rev()
        .find(|n| n.id == "acp:plan:default")
        .expect("plan node");
    let msg = nodes
        .iter()
        .rev()
        .find(|n| n.id == "acp:msg:msg-1")
        .expect("observation node");

    assert_eq!(tool.kind, TimelineNodeKind::Tool);
    assert_eq!(tool.title, "删除临时文件", "ACP title 透传为节点标题");
    assert_eq!(tool.source, "delete_file", "source 用工具名");
    assert_eq!(tool.session_id, "fake-sess-001");

    assert_eq!(plan.kind, TimelineNodeKind::Plan);
    assert_eq!(plan.title, "执行计划");
    assert_eq!(plan.source, "acp.plan");
    let plan_detail = plan.detail.as_deref().expect("plan 带条目摘要");
    assert!(
        plan_detail.contains("清理临时目录"),
        "plan detail: {plan_detail}"
    );

    assert_eq!(msg.kind, TimelineNodeKind::Observation);
    assert_eq!(msg.title, "agent 消息");
    assert_eq!(msg.source, "acp");
    // 两片中文按 messageId 聚合，顺序不丢。
    assert_eq!(msg.detail.as_deref(), Some("任务完成"));

    // 全局单调 seq：三个逻辑节点各占一个 seq，互不重复。
    let mut seqs: Vec<u32> = [tool, plan, msg].iter().map(|n| n.seq).collect();
    seqs.sort_unstable();
    seqs.dedup();
    assert_eq!(seqs.len(), 3, "三个逻辑节点的 seq 唯一单调");

    // 5) 反向权限请求：delete_file 命中硬暂停，DenyAll 裁决 Deny → 双审计落库。
    // 审批在读任务内异步完成，轮询审计直到 denied 结果记录出现。
    let audit_reader = AuditStore::new(Arc::clone(&db));
    let mut ticks = 0u32;
    let records = loop {
        let queried = audit_reader
            .query(&AuditFilter::default(), 50)
            .expect("audit query");
        if queried.iter().any(|r| r.action == "tool_call.result") || ticks >= 200 {
            break queried;
        }
        ticks += 1;
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    let approval = records
        .iter()
        .find(|r| r.action == "tool_call.approval")
        .expect("approval audit record");
    let denied = records
        .iter()
        .find(|r| r.action == "tool_call.result")
        .expect("denied result audit record");
    assert_eq!(approval.decision, PolicyDecision::Deny);
    assert_eq!(approval.result, "pending");
    assert_eq!(approval.target, "acp.delete_file");
    assert_eq!(approval.session_id.as_deref(), Some("fake-sess-001"));
    assert_eq!(denied.decision, PolicyDecision::Deny);
    assert_eq!(denied.result, "denied");
    assert_eq!(denied.target, "acp.delete_file");

    // 6) 优雅关闭：夹具在 stdin EOF 后退出码 0，shutdown 成功返回。
    host.shutdown()
        .await
        .expect("fake agent exits cleanly on EOF");
}

/// 拉起不存在的可执行文件必须失败关闭为稳定 spawn 错误码，而非 panic 或静默。
#[tokio::test]
async fn missing_binary_fails_closed_with_spawn_error() {
    let temp = tempfile::tempdir().expect("tempdir");
    let db = Arc::new(Db::open(temp.path().join("acp-missing.db")).expect("file db"));
    let bus = Arc::new(EventBus::new());
    let emitter = Arc::new(TimelineEmitter::new(bus));
    let service = deny_all_service(&db);

    let missing = temp.path().join("definitely-not-an-agent.exe");
    let spec = AgentLaunchSpec::new("ghost", missing.display().to_string());
    let err = TokioAcpHost::spawn(&spec, Some(service), Some(emitter))
        .await
        .expect_err("spawning a missing binary must error");
    assert_eq!(err.code(), "acp.spawn_failed");
    assert_eq!(err.agent_id(), Some("ghost"));
}
