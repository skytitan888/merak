// SPDX-License-Identifier: MIT

/**
 * English message dictionary (M1S6, default locale). Flat dotted keys keep lookups
 * O(1) and make parity with zh-CN mechanically checkable. Keys are technical
 * identifiers and stay English; only the values are translated. Technical tokens
 * rendered to the UI (provider id, audit action code) are NOT translated and must
 * not appear here as values.
 *
 * Interpolation uses `{name}` placeholders consumed by `translate`.
 */
export const en = {
  // ── generic / common ───────────────────────────────────────────────
  'common.retry': 'Retry',
  'common.close': 'Close',
  'common.cancel': 'Cancel',
  'common.confirm': 'Confirm',
  'common.loading': 'Loading',
  'common.copied': 'Copied',
  'common.copyDiagnostic': 'Copy diagnostic info',
  'common.genericErrorTitle': 'Something went wrong',
  'common.empty': 'Empty',
  'common.closeDialog': 'Close dialog',
  'common.closeNotification': 'Close notification',

  // ── shell / navigation ─────────────────────────────────────────────
  'nav.chat': 'Chat',
  'nav.agents': 'Agents',
  'nav.board': 'Board',
  'nav.knowledge': 'Knowledge',
  'nav.market': 'Market',
  'nav.devices': 'Device pairing',
  'nav.settings': 'Settings',
  'nav.collapse': 'Collapse navigation',
  'nav.expand': 'Expand navigation',
  'nav.primary': 'Primary navigation',
  'nav.collapseShort': 'Collapse',

  // ── title bar ──────────────────────────────────────────────────────
  'titlebar.controls': 'Window controls',
  'titlebar.minimize': 'Minimize',
  'titlebar.toggleMaximize': 'Maximize or restore',
  'titlebar.closeToTray': 'Close to tray',

  // ── coming soon ────────────────────────────────────────────────────
  'comingSoon.titleSuffix': 'is coming soon',
  'comingSoon.genericModule': 'This module',
  'comingSoon.description':
    'This entry is reserved. It will become available in a later milestone.',
  'comingSoon.planned': 'Planned',
  'comingSoon.ariaLabel': '{label} (planned)',
  'comingSoon.title': '{label} · Coming soon',

  // ── settings shell ─────────────────────────────────────────────────
  'settings.providers': 'Model providers',
  'settings.mcp': 'MCP / tools',
  'settings.security': 'Permissions & security',
  'settings.appearance': 'Appearance',
  'settings.privacy': 'Data & privacy',
  'settings.comingSoon': 'This section is scaffolded; controls arrive in a later milestone.',
  'settings.sectionNav': 'Settings sections',
  'settings.providers.desc':
    'Connect and diagnose model providers; API keys are written only to the system vault.',
  'settings.mcp.desc': 'Manage local Model Context Protocol servers and tool calls.',
  'settings.security.desc':
    'Tool approval, permission policies and security boundaries land in a later milestone.',
  'settings.appearance.desc': 'Theme, density and interface preferences land in a later milestone.',
  'settings.privacy.desc':
    'Data egress and model training toggles, all off by default; changes are audited.',
  'settings.placeholder.ariaLabel': '{label} (planned)',

  // ── appearance / language ──────────────────────────────────────────
  'appearance.title': 'Appearance',
  'appearance.languageLabel': 'Interface language',
  'appearance.languageHelp':
    'English is the default. The preference is persisted locally and applied without restarting; open work is kept when switching.',
  'appearance.language.en': 'English',
  'appearance.language.zh-CN': '简体中文',
  'appearance.languageSaving': 'Saving…',

  // ── privacy ────────────────────────────────────────────────────────
  'privacy.loadError': 'Failed to load privacy settings',
  'privacy.title': 'Data & privacy',
  'privacy.subtitle':
    'All off by default: data stays on this device and is never used for model training. Every change is written to the audit log.',
  'privacy.groupLegend': 'Compliance toggles',
  'privacy.egress.title': 'Allow data egress',
  'privacy.egress.desc':
    'When off, the app performs no cross-border or outbound data sync and stays local-first. When on, data may be transmitted to configured external services.',
  'privacy.training.title': 'Use for model training / improvement',
  'privacy.training.desc':
    'When off, your content is never used to train or improve models. Turning it on consents to submitting data under the provider terms for training.',
  'privacy.saving': 'Saving privacy settings…',
  'privacy.saveError': 'Save failed: {message}',
  'privacy.auditNote':
    'Every toggle change is recorded as a config_update audit event and can be traced in the task audit chain under Permissions & security; the safe default is all off.',
  'privacy.auditNoteLabel': 'Audit note',
  'privacy.badge.group': 'Privacy posture',
  'privacy.badge.sectionTitle': 'Privacy commitments',
  'privacy.badge.telemetryOff': 'No telemetry',
  'privacy.badge.telemetryOn': 'Telemetry on',
  'privacy.badge.egressOff': 'Local-first, no outbound data',
  'privacy.badge.egressOn': 'Data egress enabled',
  'privacy.badge.trainingOff': 'Not used for model training',
  'privacy.badge.trainingOn': 'Training use enabled',

  // ── sessions / chat ────────────────────────────────────────────────
  'sessions.composer.placeholder': 'Message Merak…',
  'sessions.composer.hint': 'Ask Merak… (Enter to send, Shift+Enter for a new line)',
  'sessions.composer.label': 'Message',
  'sessions.composer.ariaLabel': 'Chat message input',
  'sessions.composer.stopAriaLabel': 'Stop generating',
  'sessions.composer.send': 'Send',
  'sessions.composer.stop': 'Stop',
  'sessions.new': 'New session',
  'sessions.newButton': '＋ New session',
  'sessions.createFirst': 'Create your first session',
  'sessions.creating': 'Creating…',
  'sessions.rename': 'Rename',
  'sessions.delete': 'Delete',
  'sessions.archive': 'Archive',
  'sessions.restore': 'Restore',
  'sessions.save': 'Save',
  'sessions.titleInput': 'Session title',
  'sessions.archivedBadge': 'Archived',
  'sessions.renameAria': 'Rename {title}',
  'sessions.restoreAria': 'Restore {title}',
  'sessions.archiveAria': 'Archive {title}',
  'sessions.deleteAria': 'Delete {title}',
  'sessions.roleAria.user': 'Your message',
  'sessions.roleAria.assistant': "Merak's message",
  'sessions.scope.active': 'Active',
  'sessions.scope.archived': 'Archived',
  'sessions.scope.all': 'All',
  'sessions.scopeGroupLabel': 'Session archive scope',
  'sessions.sidebarAria': 'Session list',
  'sessions.searchPlaceholder': 'Search session titles…',
  'sessions.searchAria': 'Search sessions',
  'sessions.loadingList': 'Loading session list',
  'sessions.loadError': 'Unable to load the session list',
  'sessions.empty.active': 'No sessions yet',
  'sessions.empty.archived': 'No archived sessions',
  'sessions.empty.search': 'No matching sessions',
  'sessions.empty.activeDesc':
    'Create a session to start chatting; the first message generates the title automatically and everything is restored after restart.',
  'sessions.empty.archivedDesc':
    'Archived sessions are collected here and can be restored to active at any time.',
  'sessions.empty.searchDesc': 'Try another keyword, or clear the search to see every session.',
  'sessions.deleteModal.title': 'Delete session',
  'sessions.deleteModal.deleting': 'Deleting…',
  'sessions.deleteModal.confirm': 'Confirm delete',
  'sessions.deleteModal.text':
    'This deletes the session {title} and all of its messages ({count} in total). This cannot be undone.',
  'sessions.loadOlder': 'Load earlier messages',
  'sessions.loadingOlder': 'Loading earlier messages…',
  'sessions.startConversation': 'Start a new conversation',
  'sessions.startConversationDesc':
    'Send a message to see the streaming response. In the M0 phase it is driven by the local MockProvider.',
  'sessions.messageListAria': 'Chat message list',
  'sessions.historyLoading': 'Loading history messages…',
  'sessions.role.user': 'You',
  'sessions.role.assistant': 'Merak',
  'sessions.responseFailed': 'Response failed',
  'sessions.responseFailedDesc': 'The model stream ended with an error.',
  'sessions.toast.created': 'Session created',
  'sessions.toast.renamed': 'Session renamed',
  'sessions.toast.deleted': 'Session deleted',
  'sessions.toast.archived': 'Session archived',
  'sessions.toast.restored': 'Session restored',
  'sessions.chat.navAria': 'Settings entry',
  'sessions.chat.navProviders': 'Model providers',
  'sessions.chat.navMcp': 'MCP settings',
  'sessions.chat.subtitle': 'Local-first agent workbench · Session persistence · M0 mock stream',
  'messages.count': '{count} messages',

  // ── shell (drawers / panels) ───────────────────────────────────────
  'shell.skipLink': 'Skip to main content',
  'shell.toolbar': 'Shell navigation',
  'shell.openNav': 'Open navigation menu',
  'shell.openSidebar': 'Open session list',
  'shell.sidebarRegion': 'Session list region',
  'shell.mainRegion': 'Main work area',
  'shell.navDrawer': 'Navigation menu',
  'shell.navDrawerTitle': 'Navigation',
  'shell.closeNav': 'Close navigation menu',
  'shell.sidebarDrawer': 'Session list',
  'shell.sidebarDrawerTitle': 'Sessions',
  'shell.closeSidebar': 'Close session list',
  'shell.dividerAria': 'Adjust session list width',

  // ── workspace tabs ─────────────────────────────────────────────────
  'workspace.tablist': 'Main work area view switcher',
  'workspace.tab.timeline': 'Timeline',
  'workspace.tab.screen': 'Screen live',
  'workspace.tab.diff': 'Diff',
  'workspace.tab.artifact': 'Artifacts',
  'workspace.screen.title': 'Screen live · Coming soon',
  'workspace.screen.desc':
    'The live view of controlled-computer operations lands in a later release (F8/F12 capabilities).',
  'workspace.artifact.title': 'Task artifacts · Coming soon',
  'workspace.artifact.desc': 'Files and deliverables produced by the agent are collected here.',
  'workspace.diff.title': 'Change Diff',
  'workspace.diff.empty': 'No checkpoint view is available for the current session yet.',

  // ── timeline ───────────────────────────────────────────────────────
  'timeline.kind.plan': 'Plan',
  'timeline.kind.tool': 'Tool',
  'timeline.kind.observation': 'Observation',
  'timeline.kind.artifact': 'Artifact',
  'timeline.status.running': 'Running',
  'timeline.status.done': 'Done',
  'timeline.status.error': 'Failed',
  'timeline.section': 'Task step timeline',
  'timeline.nodeList': 'Step node list',
  'timeline.stepsCount': '{count} steps',
  'timeline.expandDetail': 'Details',
  'timeline.collapseDetail': 'Collapse',
  'timeline.source': 'Source: {source}',
  'timeline.clear': 'Clear',
  'timeline.empty.title': 'No steps yet',
  'timeline.empty.desc': 'Process nodes such as tool calls appear here in real time as they run.',

  // ── checkpoints / directory snapshots ─────────────────────────────
  'checkpoints.loadError': 'Failed to load checkpoints',
  'checkpoints.sidebarAria': 'Checkpoint history',
  'checkpoints.newCheckpointTitle': 'New worktree checkpoint',
  'checkpoints.labelPlaceholder': 'Checkpoint label, e.g. before refactor',
  'checkpoints.labelAria': 'Checkpoint label',
  'checkpoints.creating': 'Creating…',
  'checkpoints.create': 'Create checkpoint',
  'checkpoints.checkpointSection': 'Checkpoints (git worktree)',
  'checkpoints.emptyCheckpoints': 'No checkpoints yet',
  'checkpoints.rollback': 'Roll back',
  'checkpoints.snapshotSection': 'Directory snapshots (non-git)',
  'checkpoints.sourceDirPlaceholder': 'Absolute path of the source directory',
  'checkpoints.sourceDirAria': 'Snapshot source directory',
  'checkpoints.snapshotLabelPlaceholder': 'Snapshot label',
  'checkpoints.snapshotLabelAria': 'Snapshot label',
  'checkpoints.createSnapshot': 'Create snapshot',
  'checkpoints.emptySnapshots': 'No directory snapshots yet',
  'checkpoints.fileCount': '{count} files',
  'checkpoints.diffAria': 'Checkpoint diff',
  'checkpoints.empty.title': 'No checkpoints yet',
  'checkpoints.empty.desc':
    'Create a worktree checkpoint on the left; the file-level diff against the current working tree appears here.',
  'checkpoints.select.title': 'Select a checkpoint to view its diff',
  'checkpoints.select.desc':
    'Pick a checkpoint from the history on the left to review file changes side by side, accept them individually or all at once, and roll back in one click.',
  'checkpoints.acceptedCount': 'Accepted {accepted}/{total}',
  'checkpoints.acceptAll': 'Accept all',
  'checkpoints.diffLoadError': 'Failed to load the diff',
  'checkpoints.noDiff.title': 'No differences',
  'checkpoints.noDiff.desc': 'The current working tree is identical to this checkpoint.',
  'checkpoints.accepted': 'Accepted',
  'checkpoints.acceptFile': 'Accept this file',
  'checkpoints.fileDiffAria': 'Diff for {path}',
  'checkpoints.rollbackCheckpoint': 'Checkpoint rolled back: {count} tracked files',
  'checkpoints.rollbackSnapshot': 'Directory snapshot rolled back: {count} files restored',
  'checkpoints.byteCheck': 'Byte-level comparison',
  'checkpoints.byteMatch': 'matched ✓',
  'checkpoints.byteMismatch': 'mismatched (manual review required)',
  'checkpoints.rollbackModal.title': 'Confirm rollback',
  'checkpoints.rollbackModal.rollingBack': 'Rolling back…',
  'checkpoints.rollbackModal.confirm': 'Confirm rollback',
  'checkpoints.rollbackModal.text':
    'You are about to roll back "{label}". The checkpoint/snapshot overwrites the matching files in the current working tree and removes untracked content added after the snapshot; the backend runs a byte-level comparison and reports an error instead of a false success on mismatch. This cannot be undone in the UI.',
  'checkpoints.error.labelRequired': 'Checkpoint label cannot be empty',
  'checkpoints.error.sourceDirRequired': 'Source directory path cannot be empty',
  'checkpoints.error.snapshotLabelRequired': 'Snapshot label cannot be empty',

  // ── MCP servers / tools ───────────────────────────────────────────
  'mcp.settings.ariaLabel': 'MCP settings',
  'mcp.settings.title': 'MCP server settings',
  'mcp.settings.subtitle':
    'Manage local Model Context Protocol servers; crashed child processes are isolated and reconnected with backoff.',
  'mcp.settings.connectAll': 'Connect all',
  'mcp.settings.addServer': 'Add server',
  'mcp.settings.connectingAll': 'Connecting…',
  'mcp.settings.loadingList': 'Loading server list',
  'mcp.settings.loadError': 'Unable to load the MCP server list',
  'mcp.settings.empty.title': 'No MCP server yet',
  'mcp.settings.empty.description':
    'Add a local server (for example uvx mcp-server-fetch); once connected, its tools become callable in chat.',
  'mcp.settings.empty.action': 'Add your first server',
  'mcp.settings.deleteModal.title': 'Delete MCP server',
  'mcp.settings.deleteModal.deleting': 'Deleting…',
  'mcp.settings.deleteModal.confirm': 'Confirm delete',
  'mcp.settings.deleteModal.textPrefix': 'This deletes the configuration of ',
  'mcp.settings.deleteModal.textSuffix':
    ' and stops its child process; associated vault secrets are removed as well. This cannot be undone.',
  'mcp.settings.toast.saved': 'Saved {id}',
  'mcp.settings.toast.created': 'MCP server created',
  'mcp.settings.toast.connectAll': 'Connect requests sent for every server',
  'mcp.settings.toast.deleted': 'Deleted {id}',

  'mcp.card.status.configured': 'Configured',
  'mcp.card.status.connecting': 'Connecting',
  'mcp.card.status.connected': 'Connected',
  'mcp.card.status.failed': 'Failed',
  'mcp.card.status.disconnected': 'Disconnected',
  'mcp.card.disconnect': 'Disconnect',
  'mcp.card.working': 'Working…',
  'mcp.card.connect': 'Connect',
  'mcp.card.edit': 'Edit',
  'mcp.card.delete': 'Delete',
  'mcp.card.fieldId': 'ID',
  'mcp.card.fieldCommand': 'Command',
  'mcp.card.fieldToolCount': 'Tools',
  'mcp.card.fieldSecretEnv': 'Secret variables',
  'mcp.card.collapseTools': 'Hide tool list',
  'mcp.card.expandTools': 'Show tool list',
  'mcp.card.toolsLoadError': 'Failed to load the tool list',
  'mcp.card.noDescription': 'No description',
  'mcp.card.noTools': 'This server exposes no tools',

  'mcp.form.titleCreate': 'Add MCP server',
  'mcp.form.titleEdit': 'Edit server · {id}',
  'mcp.form.saving': 'Saving…',
  'mcp.form.save': 'Save',
  'mcp.form.idLabel': 'Server ID',
  'mcp.form.idPlaceholder': 'for example fetch',
  'mcp.form.displayNameLabel': 'Display name',
  'mcp.form.displayNamePlaceholder': 'for example Fetch Server',
  'mcp.form.commandLabel': 'Startup command',
  'mcp.form.commandPlaceholder': 'for example uvx',
  'mcp.form.argsLabel': 'Arguments (space-separated)',
  'mcp.form.argsPlaceholder': 'for example mcp-server-fetch --help',
  'mcp.form.envLabel': 'Non-secret environment variables (KEY=VALUE per line)',
  'mcp.form.secretsLabel':
    'Secret environment variables (KEY=VALUE per line; values stay in the system vault)',
  'mcp.form.hintEdit':
    'Secrets are never read back in edit mode; fill in every secret variable again.',
  'mcp.form.hintCreate':
    'Variable names and values must pair one-to-one; missing or extra entries are rejected by the backend.',
  'mcp.form.error.idRequired': 'ID is required',
  'mcp.form.error.idPattern':
    'Only letters, digits, ".", "_" and "-" are allowed, starting with a letter or digit',
  'mcp.form.error.displayNameRequired': 'Display name is required',
  'mcp.form.error.commandRequired': 'Startup command is required',
  'mcp.form.error.keyValueLine': 'Line {line} must use the KEY=VALUE format',
  'mcp.form.error.invalid': 'Please fix the errors in the form',

  'mcp.invoke.collapse': 'Hide debugger',
  'mcp.invoke.expand': 'Manual debugging',
  'mcp.invoke.argsLabel': 'Arguments (JSON object, prefilled from the inputSchema)',
  'mcp.invoke.calling': 'Calling…',
  'mcp.invoke.call': 'Call tool',
  'mcp.invoke.invalidJson': 'The arguments are not valid JSON; check the syntax.',
  'mcp.invoke.notObject':
    'Arguments must be a JSON object ({ ... }), not an array or a primitive value.',
  'mcp.invoke.resultTitle': 'Tool result',
  'mcp.invoke.toolError': 'Tool error',
  'mcp.invoke.success': 'Success',

  // ── MCP approval dialog ───────────────────────────────────────────
  'approval.dialog.title': 'Sensitive action requiring manual approval',
  'approval.dialog.submitting': 'Submitting…',
  'approval.dialog.granting': 'Granting…',
  'approval.dialog.deny': 'Deny',
  'approval.dialog.allow': 'Allow',
  'approval.dialog.grantAlways': 'Always allow',
  'approval.dialog.grantHardGatedTitle':
    'Hard-gated actions cannot be bypassed by "Always allow" and require manual approval every time',
  'approval.dialog.grantTitle':
    'Remember this tool and allow it automatically afterwards (revocable in settings)',
  'approval.dialog.session': 'Session {id}',
  'approval.dialog.fieldTarget': 'Target',
  'approval.dialog.fieldRequestId': 'Request ID',
  'approval.dialog.consequencePrefix':
    'Denying aborts this tool call immediately; the backend records ',
  'approval.dialog.consequenceSuffix':
    ' and executes nothing. Allowing continues the execution. This hard gate cannot be bypassed with Esc or an overlay click.',
  'approval.dialog.alwaysHint':
    '"Always allow" writes this tool into the local policy; later non-hard-gated calls of the same kind are allowed automatically (revocable in settings). The four hard-gated actions — payment, send message, delete and commit — cannot be authorized and always require manual approval.',
  'approval.action.payment': 'Payment',
  'approval.action.send_message': 'Send message',
  'approval.action.delete': 'Delete',
  'approval.action.commit': 'Commit',

  // ── MCP runtime error localization ────────────────────────────────
  'mcpErrors.approvalDenied.text':
    'The tool call was rejected by the approval policy: this action requires manual confirmation and the decision was deny.',
  'mcpErrors.approvalDenied.action':
    'If it really needs to run, start it again and choose allow in the approval dialog; check whether the tool name hits a hard-gated action (payment, send message, delete, commit).',
  'mcpErrors.unknownRequest.text':
    'The approval request does not exist or has already been handled; it cannot be decided twice.',
  'mcpErrors.unknownRequest.action':
    'Refresh the pending approval list and retry; if the dialog came from a stale request, simply close it.',
  'mcpErrors.fallback.text': 'The operation failed with an unrecognized error code.',
  'mcpErrors.fallback.textWithCode':
    'The operation failed with an unrecognized error code (code: {code}).',
  'mcpErrors.fallback.action':
    'Expand the raw error message below to troubleshoot, or consult the setup handbook.',

  // ── Provider runtime / config error localization ─────────────────
  'providerErrors.authFailed.text':
    'Authentication failed: the API key is invalid, expired, or not authorized for this model.',
  'providerErrors.authFailed.action':
    'Re-enter the API key in the edit dialog and confirm the account has access to the selected model.',
  'providerErrors.rateLimited.text': 'Rate limited: the server temporarily rejected the request.',
  'providerErrors.rateLimited.action':
    'Retry shortly; if it keeps happening, check the plan quota or change the base URL.',
  'providerErrors.network.text':
    'Network error: cannot reach the base URL (proxy, DNS, or the service is unreachable).',
  'providerErrors.network.action':
    'Check that the base URL is reachable; if a local proxy (such as 127.0.0.1:7890) is used, confirm the proxy is running.',
  'providerErrors.timeout.text': 'Request timed out: the server did not respond in time.',
  'providerErrors.timeout.action':
    'Retry later, or check network latency and endpoint availability.',
  'providerErrors.cancelled.text': 'The request was cancelled.',
  'providerErrors.cancelled.action':
    'This is usually a user-initiated interruption and needs no action.',
  'providerErrors.badRequest.text':
    'The server rejected the request parameters (invalid model id, parameters, or message format).',
  'providerErrors.badRequest.action':
    'Check that the default model id is in the model list of this endpoint and that the base URL path is correct (it usually ends with /v1).',
  'providerErrors.unsupported.text': 'This provider does not support the operation.',
  'providerErrors.unsupported.action':
    'Confirm the vendor kind matches the endpoint protocol (Anthropic uses Messages, OpenAI-compatible uses Chat Completions).',
  'providerErrors.unknown.text': 'The server returned an unclassified error.',
  'providerErrors.unknown.action':
    'Expand the raw error code and message below to troubleshoot, or consult section 21 of the documentation.',
  'providerErrors.invalidConfig.text': 'Invalid configuration: field validation failed.',
  'providerErrors.invalidConfig.action':
    'Check the ID, display name, and base URL (compatible endpoints must start with http(s)://).',
  'providerErrors.notFound.text': 'The provider does not exist or has been deleted.',
  'providerErrors.notFound.action': 'Refresh the list and try again.',
  'providerErrors.storageError.text': 'Local database read/write failed.',
  'providerErrors.storageError.action':
    'Restart the app; if it keeps happening, check the data directory permissions and disk space.',
  'providerErrors.vaultError.text': 'The system vault (credential store) could not be accessed.',
  'providerErrors.vaultError.action':
    'Confirm the operating system credential service is available (Windows Credential Manager) and retry shortly.',
  'providerErrors.serdeError.text': 'Configuration serialization failed.',
  'providerErrors.serdeError.action':
    'This is an internal error; please report it together with the raw message below.',
  'providerErrors.invalidId.text':
    'The provider id is empty, so a connection test cannot be started.',
  'providerErrors.invalidId.action':
    'Close the dialog, select a saved provider again and retest; refresh the list if it recurs.',
  'providerErrors.emptyModelList.text':
    'The connection succeeded, but the endpoint returned no models.',
  'providerErrors.emptyModelList.action':
    'Confirm the key has permission to list models, or enter a model id manually and then test a chat.',
  'providerErrors.fallback.text': 'The operation failed with an unrecognized error code.',
  'providerErrors.fallback.textWithCode':
    'The operation failed with an unrecognized error code (code: {code}).',
  'providerErrors.fallback.action':
    'Expand the raw error message below to troubleshoot, or consult section 21 of the documentation.',

  // ── Provider card ─────────────────────────────────────────────────
  'providers.card.kind.openai': 'OpenAI',
  'providers.card.kind.anthropic': 'Anthropic',
  'providers.card.kind.openaiCompatible': 'OpenAI compatible',
  'providers.card.secretSet': 'Key stored',
  'providers.card.secretMissing': 'No key',
  'providers.card.activeBadge': 'Current chat',
  'providers.card.switching': 'Switching…',
  'providers.card.switchBackMock': 'Switch back to Mock',
  'providers.card.setActive': 'Set as current',
  'providers.card.testing': 'Testing…',
  'providers.card.testConnection': 'Test connection',
  'providers.card.edit': 'Edit',
  'providers.card.delete': 'Delete',
  'providers.card.builtinEndpoint': 'Built-in default endpoint',
  'providers.card.connectionSuccess': 'Connected',
  'providers.card.connectionFailed': 'Connection failed',
  'providers.card.showModels': 'Show model list',
  'providers.card.hideModels': 'Hide model list',
  'providers.card.modelsLoadError': 'Failed to load the model list',
  'providers.card.noModels': 'This endpoint returned no models',
  'providers.card.unrecognizedError': 'Unrecognized error code',

  // ── Provider create/edit form ─────────────────────────────────────
  'providers.form.kind.openai': 'OpenAI (official endpoint)',
  'providers.form.kind.anthropic': 'Anthropic (official endpoint)',
  'providers.form.kind.openaiCompatible': 'OpenAI compatible (custom base URL)',
  'providers.form.titleCreate': 'Add model provider',
  'providers.form.titleEdit': 'Edit provider · {id}',
  'providers.form.saving': 'Saving…',
  'providers.form.save': 'Save',
  'providers.form.idPlaceholder': 'for example agnes',
  'providers.form.displayNameLabel': 'Display name',
  'providers.form.displayNamePlaceholder': 'for example Agnes Gateway',
  'providers.form.kindLabel': 'Vendor kind',
  'providers.form.baseUrlLabel':
    'Base URL (required for compatible endpoints; leave empty for official vendors to use the default)',
  'providers.form.baseUrlPlaceholder': 'for example https://api.example.com/v1',
  'providers.form.defaultModelLabel':
    'Default model id (enter manually, or pick it after fetching from the endpoint)',
  'providers.form.defaultModelPlaceholder': 'for example agnes-3.0-flash',
  'providers.form.fetching': 'Fetching…',
  'providers.form.fetchModels': 'Fetch endpoint models',
  'providers.form.pickModelLabel': 'Pick a fetched model (selecting fills it in)',
  'providers.form.pickModelPlaceholder': 'Select a model…',
  'providers.form.modelFetchFailed': 'Model fetch failed: {message}',
  'providers.form.hintAfterCreate':
    'Fetching is available after creation; you can also enter a model id manually without the list.',
  'providers.form.hintBeforeCreate':
    'After saving the provider, the model list can be fetched from the endpoint while editing.',
  'providers.form.apiKeyLabel': 'API key (stored only in the system vault, never read back)',
  'providers.form.apiKeyPlaceholderEdit': 'Leave empty to keep the existing key',
  'providers.form.apiKeyHintEdit':
    'Secrets are never read back in edit mode; filling in rotates the key, leaving empty keeps it unchanged.',
  'providers.form.apiKeyHintCreate':
    'The plaintext is written only to the platform credential store; neither the config nor logs retain it.',
  'providers.form.error.idRequired': 'ID is required',
  'providers.form.error.idPattern':
    'Only letters, digits, ".", "_" and "-" are allowed, starting with a letter or digit',
  'providers.form.error.displayNameRequired': 'Display name is required',
  'providers.form.error.baseUrlRequired': 'A custom compatible endpoint requires a base URL',
  'providers.form.error.baseUrlScheme': 'Must start with http:// or https://',
  'providers.form.error.apiKeyRequired': 'An API key is required when creating a provider',
  'providers.form.error.invalid': 'Please fix the errors in the form',

  // ── Provider settings view ────────────────────────────────────────
  'providers.settings.ariaLabel': 'Model provider settings',
  'providers.settings.title': 'Model provider settings',
  'providers.settings.subtitle':
    'Connect OpenAI, Anthropic, or any OpenAI-compatible gateway; the API key is stored only in the system vault, never read back or logged.',
  'providers.settings.add': 'Add provider',
  'providers.settings.loadingList': 'Loading provider list',
  'providers.settings.loadError': 'Unable to load the provider list',
  'providers.settings.empty.title': 'No model provider yet',
  'providers.settings.empty.description':
    'Add an OpenAI-compatible endpoint (fill in the base URL and API key); once the connection test passes, real models are available in chat.',
  'providers.settings.empty.action': 'Add your first provider',
  'providers.settings.deleteModal.title': 'Delete provider',
  'providers.settings.deleteModal.deleting': 'Deleting…',
  'providers.settings.deleteModal.confirm': 'Confirm delete',
  'providers.settings.deleteModal.textPrefix': 'This deletes the configuration of ',
  'providers.settings.deleteModal.textSuffix':
    ' and clears its associated vault secret. This cannot be undone.',
  'providers.settings.toast.saved': 'Saved {id}',
  'providers.settings.toast.created': 'Provider created',
  'providers.settings.toast.deleted': 'Deleted {id}',

  // ── Security: task audit chain ────────────────────────────────────
  'security.action.config_update': 'Config update',
  'security.action.provider_connect': 'Provider connect',
  'security.action.message_send': 'Message send',
  'security.action.tool_call': 'Tool call',
  'security.decision.allow': 'Allow',
  'security.decision.ask': 'Pending approval',
  'security.decision.deny': 'Deny',
  'security.title': 'Task audit chain',
  'security.subtitle1':
    'View the full action chain of a task from trigger to finish by session, including manual approval decisions and execution results.',
  'security.subtitle2': 'It can be exported as a JSONL archive.',
  'security.selectLabel': 'Select a session (task)',
  'security.placeholderNoSession': 'No sessions yet',
  'security.placeholderSelect': 'Select a session',
  'security.exportPathLabel': 'JSONL export path',
  'security.exportPathPlaceholder': 'e.g. C:\\merak-audit\\task.jsonl',
  'security.exportButton': 'Export action chain',
  'security.exporting': 'Exporting…',
  'security.exportSuccess': 'Exported {count} records to {path}',
  'security.skeletonAria': 'Loading audit chain',
  'security.loadErrorTitle': 'Failed to load the audit chain',
  'security.unknownError': 'Unknown error',
  'security.emptyNoSessionTitle': 'No sessions yet',
  'security.emptyNoSessionDesc':
    'Once you create a session and it makes tool calls, a traceable task audit chain appears here.',
  'security.emptyNoRecordTitle': 'No audit records for this session',
  'security.emptyNoRecordDesc':
    'Tool calls, approvals and result actions in the session are recorded here in real time as they run.',
  'security.chainAria': 'Task action chain (chronological order)',
  'security.fieldTarget': 'Target',
  'security.fieldResult': 'Result',
  'security.fieldCheckpoint': 'Checkpoint',
  'security.error.pathRequired': 'The export path cannot be empty',
  'security.error.sessionRequired': 'Select a session first',

  // ── Multi-agent board (M2S10) ─────────────────────────────────────
  'board.title': 'Multi-agent board',
  'board.subtitle': 'Live status of parallel agent runs, grouped per run with approval state.',
  'board.seqLabel': 'Projection #{seq}',
  'board.reconcile.reconciling': 'Reconciling with the authoritative snapshot…',
  'board.reconcile.reconciled': 'Snapshot reconciled',
  'board.reconcile.failed': 'Snapshot out of sync — retry',
  'board.reconcile.action': 'Re-sync now',
  'board.empty.title': 'No agent run yet',
  'board.empty.description':
    'When a goal fans out into parallel agent runs, each run appears here with its live status, approval requests and outcome.',
  'board.listAria': 'Agent runs',
  'board.run.agentLabel': 'Agent',
  'board.run.runLabel': 'Run',
  'board.run.updatedAt': 'Updated {time}',
  'board.run.neverUpdated': 'Not started yet',
  'board.status.queued': 'Queued',
  'board.status.running': 'Running',
  'board.status.succeeded': 'Succeeded',
  'board.status.failed': 'Failed',
  'board.status.cancelled': 'Cancelled',
  'board.approval.waiting': 'Waiting for approval',
  'board.counts.queued': 'Queued',
  'board.counts.running': 'Running',
  'board.counts.waitingApproval': 'Awaiting approval',
  'board.counts.succeeded': 'Succeeded',
  'board.counts.failed': 'Failed',
  'board.counts.cancelled': 'Cancelled',
  'board.summary.total': '{total} run(s)',
  'board.summary.allTerminal': 'All runs finished',
  'board.liveRegion': 'Board status updated',
  'board.review.expand': 'Review changes',
  'board.review.collapse': 'Hide review',
  'board.review.listAria': 'Run checkpoints',
  'board.review.labelPlaceholder': 'Checkpoint label',
  'board.review.labelAria': 'New run checkpoint label',
  'board.review.create': 'Checkpoint',
  'board.review.creating': 'Creating…',
  'board.review.rollback': 'Roll back',
  'board.review.emptyCheckpoints': 'No checkpoint for this run yet.',
  'board.review.diffAria': 'Run diff review',
  'board.review.fileDiffAria': 'Diff for {path}',
  'board.review.loadError': 'Failed to load run checkpoints',
  'board.review.diffLoadError': 'Failed to load diff',
  'board.review.noDiff.title': 'No changes',
  'board.review.noDiff.desc': 'The working tree matches this checkpoint.',
  'board.review.error.labelRequired': 'Checkpoint label must not be empty.',
  'board.review.rollbackResult': 'Run {run} rolled back ({count} tracked file(s)). ',
  'board.review.byteMatch': 'Byte-identical check passed.',
  'board.review.byteMismatch': 'Byte-identity check failed.',
  'board.review.rollbackModal.title': 'Roll back this run?',
  'board.review.rollbackModal.confirm': 'Roll back',
  'board.review.rollbackModal.rollingBack': 'Rolling back…',
  'board.review.rollbackModal.text':
    'Roll back run {run} to checkpoint “{label}”? Only this run’s working tree is affected; other runs stay untouched.',
} as const;

export type EnMessageKey = keyof typeof en;
