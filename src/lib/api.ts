import { apiCall } from './apiAdapter';
import type { HooksConfiguration } from '@/types/hooks';

/** Process type for tracking in ProcessRegistry */
export type ProcessType = 
  | { AgentRun: { agent_id: number; agent_name: string } }
  | { ClaudeSession: { session_id: string } };

/** Information about a running process */
export interface ProcessInfo {
  run_id: number;
  process_type: ProcessType;
  pid: number;
  started_at: string;
  project_path: string;
  task: string;
  model: string;
}

/**
 * Represents a project in the ~/.claude/projects directory
 */
export interface Project {
  /** The project ID (derived from the directory name) */
  id: string;
  /** The original project path (decoded from the directory name) */
  path: string;
  /** List of session IDs (JSONL file names without extension) */
  sessions: string[];
  /** Unix timestamp when the project directory was created */
  created_at: number;
  /** Unix timestamp of the most recent session (if any) */
  most_recent_session?: number;
}

/**
 * Represents a session with its metadata
 */
export interface Session {
  /** The session ID (UUID) */
  id: string;
  /** The project ID this session belongs to */
  project_id: string;
  /** The project path */
  project_path: string;
  /** Optional todo data associated with this session */
  todo_data?: any;
  /** Unix timestamp when the session file was created */
  created_at: number;
  /** First user message content (if available) */
  first_message?: string;
  /** Timestamp of the first user message (if available) */
  message_timestamp?: string;
}

/**
 * Represents the settings from ~/.claude/settings.json
 */
export interface ClaudeSettings {
  [key: string]: any;
}

/** Stored in `providers.config_json`; maps to ANTHROPIC_* env at runtime */
export interface LlmProviderConfigPayload {
  /** → ANTHROPIC_BASE_URL */
  baseUrl: string;
  /** → ANTHROPIC_AUTH_TOKEN */
  authToken: string;
  /** → ANTHROPIC_MODEL */
  model: string;
  /** → ANTHROPIC_SMALL_FAST_MODEL; empty → MODEL */
  smallFastModel: string;
  /** → ANTHROPIC_DEFAULT_HAIKU_MODEL */
  defaultHaikuModel: string;
  /** → ANTHROPIC_DEFAULT_SONNET_MODEL */
  defaultSonnetModel: string;
  /** → ANTHROPIC_DEFAULT_OPUS_MODEL */
  defaultOpusModel: string;
}

export interface LlmProviderRow {
  id: string;
  name: string;
  config: LlmProviderConfigPayload;
}

/**
 * Represents the Claude Code version status
 */
export interface ClaudeVersionStatus {
  /** Whether Claude Code is installed and working */
  is_installed: boolean;
  /** The version string if available */
  version?: string;
  /** The full output from the command */
  output: string;
}

/**
 * Represents a CLAUDE.md file found in the project
 */
export interface ClaudeMdFile {
  /** Relative path from the project root */
  relative_path: string;
  /** Absolute path to the file */
  absolute_path: string;
  /** File size in bytes */
  size: number;
  /** Last modified timestamp */
  modified: number;
}

/**
 * Represents a file or directory entry
 */
export interface FileEntry {
  name: string;
  path: string;
  is_directory: boolean;
  size: number;
  extension?: string;
}

/**
 * Represents a Claude installation found on the system
 */
export interface ClaudeInstallation {
  /** Full path to the Claude binary */
  path: string;
  /** Version string if available */
  version?: string;
  /** Source of discovery (e.g., "nvm", "system", "homebrew", "which") */
  source: string;
  /** Type of installation */
  installation_type: "System" | "Custom";
}

// Agent API types
// ── Task Kanban Board Types ──────────────────────────────────────────────────

export type TaskStatus =
  | 'draft'
  | 'open'
  | 'in_progress'
  | 'testing'
  | 'completed'
  | 'interrupted';

export type TaskType = 'task' | 'bug';

/** A task on the kanban board */
export interface Task {
  id: string;
  project_id: string;
  title: string;
  description?: string;
  status: TaskStatus;
  task_type: TaskType;
  role_type?: string;
  assignee_agent_id?: string;
  assignee_project_agent_id?: string;
  assignee_agent_name?: string;
  assignee_agent_icon?: string;
  session_id?: string;
  last_checkpoint_id?: string;
  parent_task_id?: string;
  source_message_id?: string;
  crash_count: number;
  qa_crash_count: number;
  qa_fail_count: number;
  qa_notes?: string;
  touches_files?: string;
  assigned_at?: string;
  started_execution_at?: string;
  completed_at?: string;
  wave?: number;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

/** Payload for task-created event */
export interface TaskCreatedPayload {
  project_id: string;
  task: Task;
}

/** Payload for task-changed event */
export interface TaskChangedPayload {
  project_id: string;
  task: Task;
  old_status: string;
}

// ── GSDT (Get Shit Done Team) plan types ─────────────────────────────────────

/** Plan info read from .planning/phases (no assignment yet). */
export interface GsdtPlanInfo {
  plan_id: string;
  phase_dir: string;
  phase_number: string;
  wave: number;
  objective: string;
  files_modified: string[];
  has_summary: boolean;
}

/** One GSDT plan with its assignment status (for list_gsdt_plans response). Backend uses flatten so all fields at top level. */
export interface GsdtPlanWithAssignment extends GsdtPlanInfo {
  status: string;
  assignee_project_agent_id?: string;
  assignee_agent_name?: string;
  session_id?: string;
}

/** Result of gsdt_execute_phase. */
export interface GsdtExecutePhaseResult {
  phase_number: string;
  enqueued: number;
  message: string;
}

/** Payload for gsdt-assignment event (plan assigned / completed). */
export interface GsdtAssignmentPayload {
  plan_id: string;
  assignee_agent_name?: string;
  session_id?: string | null;
  status: string;
}

/** 未完成的 GSDT 会话信息（用于 App 启动时恢复） */
export interface UnfinishedGsdtSession {
  project_id: string;
  project_name: string;
  project_path: string;
  plan_id: string;
  phase_dir: string;
  status: string;  // in_progress, testing
  session_id?: string;
  assignee_agent_name?: string;
  objective: string;
}

// ── End Task Kanban Board Types ──────────────────────────────────────────────

export interface Agent {
  id?: string;
  name: string;
  icon: string;
  color?: string;
  nickname?: string;
  gender?: string;
  agent_type: string;
  system_prompt: string;
  default_task?: string;
  model: string;
  tools?: string;
  enable_file_read?: boolean;
  enable_file_write?: boolean;
  enable_network?: boolean;
  hooks?: string;
  settings?: string;
  role_type?: string;
  created_at: string;
  updated_at: string;
  /** agent 在某个项目中的席位 ID（project_agents.id），仅 listProjectAgents 返回时携带 */
  project_agent_id?: string;
  /** 该成员在此项目中使用的 Git 仓库地址（仅 listProjectAgents 返回时携带） */
  git_repo?: string;
  /** 该成员在此项目中使用的 Git 分支（仅 listProjectAgents 返回时携带） */
  git_branch?: string;
  /** 该成员专属工作目录（配置了 git_repo 时自动 clone 到此路径，格式 branch@agent_name） */
  work_dir?: string;
}

export interface AgentExport {
  version: number;
  exported_at: string;
  agent: {
    name: string;
    icon: string;
    system_prompt: string;
    default_task?: string;
    model: string;
    hooks?: string;
  };
}

export interface GitHubAgentFile {
  name: string;
  path: string;
  download_url: string;
  size: number;
  sha: string;
}

export interface AgentRun {
  id?: number;
  agent_id: number;
  agent_name: string;
  agent_icon: string;
  task: string;
  model: string;
  project_path: string;
  session_id: string;
  status: string; // 'pending', 'running', 'completed', 'failed', 'cancelled'
  pid?: number;
  process_started_at?: string;
  created_at: string;
  completed_at?: string;
}

export interface AgentRunMetrics {
  duration_ms?: number;
  total_tokens?: number;
  cost_usd?: number;
  message_count?: number;
}

export interface AgentRunWithMetrics {
  id?: number;
  agent_id: number;
  agent_name: string;
  agent_icon: string;
  task: string;
  model: string;
  project_path: string;
  session_id: string;
  status: string; // 'pending', 'running', 'completed', 'failed', 'cancelled'
  pid?: number;
  duration_ms?: number;
  total_tokens?: number;
  process_started_at?: string;
  created_at: string;
  completed_at?: string;
  metrics?: AgentRunMetrics;
  output?: string; // Real-time JSONL content
}

// Usage Dashboard types
export interface UsageEntry {
  project: string;
  timestamp: string;
  model: string;
  input_tokens: number;
  output_tokens: number;
  cache_write_tokens: number;
  cache_read_tokens: number;
  cost: number;
}

export interface ModelUsage {
  model: string;
  total_cost: number;
  total_tokens: number;
  input_tokens: number;
  output_tokens: number;
  cache_creation_tokens: number;
  cache_read_tokens: number;
  session_count: number;
}

export interface DailyUsage {
  date: string;
  total_cost: number;
  total_tokens: number;
  models_used: string[];
}

export interface ProjectUsage {
  project_path: string;
  project_name: string;
  total_cost: number;
  total_tokens: number;
  session_count: number;
  last_used: string;
}

export interface UsageStats {
  total_cost: number;
  total_tokens: number;
  total_input_tokens: number;
  total_output_tokens: number;
  total_cache_creation_tokens: number;
  total_cache_read_tokens: number;
  total_sessions: number;
  by_model: ModelUsage[];
  by_date: DailyUsage[];
  by_project: ProjectUsage[];
}

/**
 * Represents a checkpoint in the session timeline
 */
export interface Checkpoint {
  id: string;
  sessionId: string;
  projectId: string;
  messageIndex: number;
  timestamp: string;
  description?: string;
  parentCheckpointId?: string;
  metadata: CheckpointMetadata;
}

/**
 * Metadata associated with a checkpoint
 */
export interface CheckpointMetadata {
  totalTokens: number;
  modelUsed: string;
  userPrompt: string;
  fileChanges: number;
  snapshotSize: number;
}

/**
 * Represents a file snapshot at a checkpoint
 */
export interface FileSnapshot {
  checkpointId: string;
  filePath: string;
  content: string;
  hash: string;
  isDeleted: boolean;
  permissions?: number;
  size: number;
}

/**
 * Represents a node in the timeline tree
 */
export interface TimelineNode {
  checkpoint: Checkpoint;
  children: TimelineNode[];
  fileSnapshotIds: string[];
}

/**
 * The complete timeline for a session
 */
export interface SessionTimeline {
  sessionId: string;
  rootNode?: TimelineNode;
  currentCheckpointId?: string;
  autoCheckpointEnabled: boolean;
  checkpointStrategy: CheckpointStrategy;
  totalCheckpoints: number;
}

/**
 * Strategy for automatic checkpoint creation
 */
export type CheckpointStrategy = 'manual' | 'per_prompt' | 'per_tool_use' | 'smart';

/**
 * Result of a checkpoint operation
 */
export interface CheckpointResult {
  checkpoint: Checkpoint;
  filesProcessed: number;
  warnings: string[];
}

/**
 * Diff between two checkpoints
 */
export interface CheckpointDiff {
  fromCheckpointId: string;
  toCheckpointId: string;
  modifiedFiles: FileDiff[];
  addedFiles: string[];
  deletedFiles: string[];
  tokenDelta: number;
}

/**
 * Diff for a single file
 */
export interface FileDiff {
  path: string;
  additions: number;
  deletions: number;
  diffContent?: string;
}

/**
 * Represents an MCP server configuration
 */
export interface MCPServer {
  /** Server name/identifier */
  name: string;
  /** Transport type: "stdio" or "sse" */
  transport: string;
  /** Command to execute (for stdio) */
  command?: string;
  /** Command arguments (for stdio) */
  args: string[];
  /** Environment variables */
  env: Record<string, string>;
  /** URL endpoint (for SSE) */
  url?: string;
  /** Configuration scope: "local", "project", or "user" */
  scope: string;
  /** Whether the server is currently active */
  is_active: boolean;
  /** Server status */
  status: ServerStatus;
}

/**
 * Server status information
 */
export interface ServerStatus {
  /** Whether the server is running */
  running: boolean;
  /** Last error message if any */
  error?: string;
  /** Last checked timestamp */
  last_checked?: number;
}

/**
 * MCP configuration for project scope (.mcp.json)
 */
export interface MCPProjectConfig {
  mcpServers: Record<string, MCPServerConfig>;
}

/**
 * Individual server configuration in .mcp.json
 */
export interface MCPServerConfig {
  command: string;
  args: string[];
  env: Record<string, string>;
}

/**
 * Represents a custom slash command
 */
export interface SlashCommand {
  /** Unique identifier for the command */
  id: string;
  /** Command name (without prefix) */
  name: string;
  /** Full command with prefix (e.g., "/project:optimize") */
  full_command: string;
  /** Command scope: "project" or "user" */
  scope: string;
  /** Optional namespace (e.g., "frontend" in "/project:frontend:component") */
  namespace?: string;
  /** Path to the markdown file */
  file_path: string;
  /** Command content (markdown body) */
  content: string;
  /** Optional description from frontmatter */
  description?: string;
  /** Allowed tools from frontmatter */
  allowed_tools: string[];
  /** Whether the command has bash commands (!) */
  has_bash_commands: boolean;
  /** Whether the command has file references (@) */
  has_file_references: boolean;
  /** Whether the command uses $ARGUMENTS placeholder */
  accepts_arguments: boolean;
}

/**
 * Result of adding a server
 */
export interface AddServerResult {
  success: boolean;
  message: string;
  server_name?: string;
}

/**
 * Import result for multiple servers
 */
export interface ImportResult {
  imported_count: number;
  failed_count: number;
  servers: ImportServerResult[];
}

/**
 * Result for individual server import
 */
export interface ImportServerResult {
  name: string;
  success: boolean;
  error?: string;
}

/**
 * Message structure for the database
 */
export interface Message {
  id: string;
  project_id: string;
  sender_id: string;
  sender_name: string;
  sender_avatar?: string; // icon
  sender_color?: string;  // background color
  target_id: string;
  target_name?: string;
  content: string;
  json_content?: string; // raw json from Claude
  message_type: string; // "user", "thinking", "response", "synthesis"
  created_at: string;
}

// ── Preset project token usage types ────────────────────────────────────────

export interface RoleTokenUsage {
  sender_id: string;
  sender_name: string;
  role_type: string;
  input_tokens: number;
  output_tokens: number;
  cache_creation_tokens: number;
  cache_read_tokens: number;
  total_tokens: number;
  cost_usd: number;
  message_count: number;
}

export interface PresetProjectTokenUsage {
  project_id: string;
  total_input_tokens: number;
  total_output_tokens: number;
  total_cache_creation_tokens: number;
  total_cache_read_tokens: number;
  total_tokens: number;
  total_cost_usd: number;
  total_messages: number;
  by_role: RoleTokenUsage[];
}

// ── Claude Content Blocks Types ─────────────────────────────────────────────

/** Claude API 返回的 content block 类型 */
export type ClaudeContentBlockType = 'text' | 'tool_use' | 'tool_result' | 'thinking' | 'image_url';

/** Claude text content block */
export interface ClaudeTextBlock {
  type: 'text';
  text: string;
}

/** Claude tool_use content block (function call request) */
export interface ClaudeToolUseBlock {
  type: 'tool_use';
  id: string;
  name: string;
  input: Record<string, unknown>;
}

/** Claude tool_result content block (function call result) */
export interface ClaudeToolResultBlock {
  type: 'tool_result';
  tool_use_id: string;
  content?: string;
  is_error?: boolean;
}

export interface AnsweredToolUseRecord {
  session_id: string;
  tool_use_id: string;
}

/** Claude thinking content block (reasoning) */
export interface ClaudeThinkingBlock {
  type: 'thinking';
  thinking: string;
}

/** Claude image_url content block */
export interface ClaudeImageUrlBlock {
  type: 'image_url';
  image_url: {
    url: string;
  };
}

/** Union of all Claude content block types */
export type ClaudeContentBlock =
  | ClaudeTextBlock
  | ClaudeToolUseBlock
  | ClaudeToolResultBlock
  | ClaudeThinkingBlock
  | ClaudeImageUrlBlock;

/** Convert Claude Code `stream-json` system lines into readable markdown text blocks. */
function parseSystemStreamMessage(parsed: Record<string, unknown>): ClaudeContentBlock[] {
  const subtype = parsed.subtype;
  if (subtype === 'task_started') {
    return [buildSystemTaskStartedTextBlock(parsed)];
  }
  if (subtype === 'task_progress') {
    return [buildSystemTaskProgressTextBlock(parsed)];
  }
  if (subtype === 'task_notification') {
    return [buildSystemTaskNotificationTextBlock(parsed)];
  }
  // init / error / api_retry / unknown — no structured card; avoid raw JSON in chat
  return [];
}

function str(v: unknown): string {
  return typeof v === 'string' ? v : v == null ? '' : String(v);
}

function buildSystemTaskStartedTextBlock(p: Record<string, unknown>): ClaudeTextBlock {
  const description = str(p.description).trim();
  const taskId = str(p.task_id).trim();
  const taskType = str(p.task_type).trim();
  const prompt = str(p.prompt).trim();
  const toolUseId = str(p.tool_use_id).trim();
  const lines: string[] = ['### 任务已开始', ''];
  if (description) {
    lines.push(`**${description}**`, '');
  }
  const meta: string[] = [];
  if (taskId) meta.push(`- 任务 ID：\`${taskId}\``);
  if (taskType) meta.push(`- 类型：${taskType}`);
  if (toolUseId) meta.push(`- 工具调用：\`${toolUseId}\``);
  if (meta.length) {
    lines.push(...meta, '');
  }
  if (prompt) {
    lines.push('---', '', prompt);
  }
  return { type: 'text', text: lines.join('\n') };
}

function buildSystemTaskProgressTextBlock(p: Record<string, unknown>): ClaudeTextBlock {
  const description = str(p.description).trim();
  const taskId = str(p.task_id).trim();
  const lastTool = str(p.last_tool_name).trim();
  const usage = p.usage;
  let usageLine = '';
  if (usage && typeof usage === 'object' && usage !== null) {
    const u = usage as Record<string, unknown>;
    const parts: string[] = [];
    if (typeof u.total_tokens === 'number') parts.push(`tokens ${u.total_tokens}`);
    if (typeof u.tool_uses === 'number') parts.push(`工具 ${u.tool_uses} 次`);
    if (typeof u.duration_ms === 'number') parts.push(`耗时 ${u.duration_ms} ms`);
    if (parts.length) usageLine = parts.join(' · ');
  }
  const lines: string[] = ['### 任务进度', ''];
  if (description) {
    lines.push(`**${description}**`, '');
  }
  if (taskId) lines.push(`- 任务 ID：\`${taskId}\``);
  if (lastTool) lines.push(`- 最近工具：\`${lastTool}\``);
  if (usageLine) lines.push(`- ${usageLine}`);
  return { type: 'text', text: lines.join('\n') };
}

function buildSystemTaskNotificationTextBlock(p: Record<string, unknown>): ClaudeTextBlock {
  const summary = str(p.summary).trim();
  const status = str(p.status).trim();
  const taskId = str(p.task_id).trim();
  const outputFile = str(p.output_file).trim();
  const lines = ['### 任务通知', ''];
  if (summary) lines.push(`**${summary}**`, '');
  if (status) lines.push(`- 状态：${status}`);
  if (taskId) lines.push(`- 任务 ID：\`${taskId}\``);
  if (outputFile) lines.push(`- 输出：\`${outputFile}\``);
  return { type: 'text', text: lines.join('\n') };
}

/** 解析 json_content 为 content blocks 数组 */
export function parseClaudeContent(jsonContent: string | undefined): ClaudeContentBlock[] {
  if (!jsonContent) return [];

  try {
    const parsed = JSON.parse(jsonContent);

    // Skip request types: user messages sent to agent, system hooks, etc.
    const msgType = parsed.type;
    if (msgType === 'user') {
      return [];
    }

    if (msgType === 'system') {
      return parseSystemStreamMessage(parsed as Record<string, unknown>);
    }

    // Handle result type: summary line may include `permission_denials` (AskUserQuestion denied in headless CLI).
    // Surface those as synthetic tool_use blocks so ProjectChatView can render the same choice UI.
    if (msgType === 'result' && (parsed.result || parsed.permission_denials)) {
      const blocks: ClaudeContentBlock[] = [];
      const denials = parsed.permission_denials;
      let hasAskUserQuestion = false;
      if (Array.isArray(denials)) {
        for (const d of denials as Array<{
          tool_name?: string;
          tool_use_id?: string;
          tool_input?: Record<string, unknown>;
        }>) {
          if (
            d?.tool_name === 'AskUserQuestion' &&
            d?.tool_use_id &&
            d?.tool_input &&
            typeof d.tool_input === 'object'
          ) {
            blocks.push({
              type: 'tool_use',
              id: String(d.tool_use_id),
              name: 'AskUserQuestion',
              input: d.tool_input,
            });
            hasAskUserQuestion = true;
          }
        }
      }
      if (!hasAskUserQuestion && typeof parsed.result === 'string' && parsed.result.length > 0) {
        blocks.push({ type: 'text', text: parsed.result });
      }
      if (blocks.length > 0) {
        return blocks;
      }
    }

    // Handle array of blocks (standard Claude API response)
    if (Array.isArray(parsed)) {
      return parsed as ClaudeContentBlock[];
    }

    // Handle Claude API response format: { message: { content: [...] } }
    if (parsed.message && parsed.message.content && Array.isArray(parsed.message.content)) {
      return parsed.message.content as ClaudeContentBlock[];
    }

    // Handle wrapped format { "content": [...] }
    if (parsed.content && Array.isArray(parsed.content)) {
      return parsed.content as ClaudeContentBlock[];
    }

    // Handle single text block (fallback)
    if (typeof parsed === 'string') {
      return [{ type: 'text', text: parsed }];
    }

    // Handle object with type field (but skip non-response types)
    if (parsed.type) {
      return [parsed as ClaudeContentBlock];
    }

    return [];
  } catch {
    // If parsing fails, return empty array so fallbackContent is used
    return [];
  }
}

/** 从 content blocks 中提取纯文本 */
export function extractTextFromBlocks(blocks: ClaudeContentBlock[]): string {
  return blocks
    .filter((b): b is ClaudeTextBlock => b.type === 'text')
    .map(b => b.text)
    .join('\n');
}

/** 检查 blocks 是否包含工具调用 */
export function hasToolUse(blocks: ClaudeContentBlock[]): boolean {
  return blocks.some(b => b.type === 'tool_use');
}

/** 获取所有工具调用 */
export function getToolUses(blocks: ClaudeContentBlock[]): ClaudeToolUseBlock[] {
  return blocks.filter((b): b is ClaudeToolUseBlock => b.type === 'tool_use');
}

/**
 * English name structure from name_generator
 */
export interface EnglishName {
  zh: string;
  en: string;
  gender: string; // "男" or "女"
}

/**
 * Member process status
 * project_agent_id: agent 在某个项目中的席位 ID（project_agents.id）
 */
export interface MemberProcessStatus {
  project_agent_id: string;
  status: "pending" | "running" | "completed" | "stopped" | "error";
}

/**
 * API client for interacting with the Rust backend
 */
export const api = {
  /**
   * Gets the user's home directory path
   * @returns Promise resolving to the home directory path
   */
  async getHomeDirectory(): Promise<string> {
    try {
      return await apiCall<string>("get_home_directory");
    } catch (error) {
      console.error("Failed to get home directory:", error);
      return "/";
    }
  },

  /**
   * Lists all projects in the ~/.claude/projects directory
   * @returns Promise resolving to an array of projects
   */
  async listProjects(): Promise<Project[]> {
    try {
      return await apiCall<Project[]>("list_projects");
    } catch (error) {
      console.error("Failed to list projects:", error);
      throw error;
    }
  },

  /**
   * Creates a new project for the given directory path
   * @param path - The directory path to create a project for
   * @returns Promise resolving to the created project
   */
  async createProject(path: string): Promise<Project> {
    try {
      return await apiCall<Project>('create_project', { path });
    } catch (error) {
      console.error("Failed to create project:", error);
      throw error;
    }
  },

  /**
   * Retrieves sessions for a specific project
   * @param projectId - The ID of the project to retrieve sessions for
   * @returns Promise resolving to an array of sessions
   */
  async getProjectSessions(projectId: string): Promise<Session[]> {
    try {
      return await apiCall<Session[]>('get_project_sessions', { projectId });
    } catch (error) {
      console.error("Failed to get project sessions:", error);
      throw error;
    }
  },

  /**
   * Fetch list of agents from GitHub repository
   * @returns Promise resolving to list of available agents on GitHub
   */
  async fetchGitHubAgents(): Promise<GitHubAgentFile[]> {
    try {
      return await apiCall<GitHubAgentFile[]>('fetch_github_agents');
    } catch (error) {
      console.error("Failed to fetch GitHub agents:", error);
      throw error;
    }
  },

  /**
   * Fetch and preview a specific agent from GitHub
   * @param downloadUrl - The download URL for the agent file
   * @returns Promise resolving to the agent export data
   */
  async fetchGitHubAgentContent(downloadUrl: string): Promise<AgentExport> {
    try {
      return await apiCall<AgentExport>('fetch_github_agent_content', { downloadUrl });
    } catch (error) {
      console.error("Failed to fetch GitHub agent content:", error);
      throw error;
    }
  },

  /**
   * Import an agent directly from GitHub
   * @param downloadUrl - The download URL for the agent file
   * @returns Promise resolving to the imported agent
   */
  async importAgentFromGitHub(downloadUrl: string): Promise<Agent> {
    try {
      return await apiCall<Agent>('import_agent_from_github', { downloadUrl });
    } catch (error) {
      console.error("Failed to import agent from GitHub:", error);
      throw error;
    }
  },

  /**
   * Reads the Claude settings file
   * @returns Promise resolving to the settings object
   */
  async getClaudeSettings(): Promise<ClaudeSettings> {
    try {
      const result = await apiCall<{ data: ClaudeSettings }>("get_claude_settings");
      console.log("Raw result from get_claude_settings:", result);
      
      // The Rust backend returns ClaudeSettings { data: ... }
      // We need to extract the data field
      if (result && typeof result === 'object' && 'data' in result) {
        return result.data;
      }
      
      // If the result is already the settings object, return it
      return result as ClaudeSettings;
    } catch (error) {
      console.error("Failed to get Claude settings:", error);
      throw error;
    }
  },

  /**
   * Opens a new Claude Code session
   * @param path - Optional path to open the session in
   * @returns Promise resolving when the session is opened
   */
  async openNewSession(path?: string): Promise<string> {
    try {
      return await apiCall<string>("open_new_session", { path });
    } catch (error) {
      console.error("Failed to open new session:", error);
      throw error;
    }
  },

  /**
   * Reads the CLAUDE.md system prompt file
   * @returns Promise resolving to the system prompt content
   */
  async getSystemPrompt(): Promise<string> {
    try {
      return await apiCall<string>("get_system_prompt");
    } catch (error) {
      console.error("Failed to get system prompt:", error);
      throw error;
    }
  },

  /**
   * Checks if Claude Code is installed and gets its version
   * @returns Promise resolving to the version status
   */
  async checkClaudeVersion(): Promise<ClaudeVersionStatus> {
    try {
      return await apiCall<ClaudeVersionStatus>("check_claude_version");
    } catch (error) {
      console.error("Failed to check Claude version:", error);
      throw error;
    }
  },

  /**
   * Saves the CLAUDE.md system prompt file
   * @param content - The new content for the system prompt
   * @returns Promise resolving when the file is saved
   */
  async saveSystemPrompt(content: string): Promise<string> {
    try {
      return await apiCall<string>("save_system_prompt", { content });
    } catch (error) {
      console.error("Failed to save system prompt:", error);
      throw error;
    }
  },

  /**
   * Saves the Claude settings file
   * @param settings - The settings object to save
   * @returns Promise resolving when the settings are saved
   */
  async saveClaudeSettings(settings: ClaudeSettings): Promise<string> {
    try {
      return await apiCall<string>("save_claude_settings", { settings });
    } catch (error) {
      console.error("Failed to save Claude settings:", error);
      throw error;
    }
  },

  /**
   * Finds all CLAUDE.md files in a project directory
   * @param projectPath - The absolute path to the project
   * @returns Promise resolving to an array of CLAUDE.md files
   */
  async findClaudeMdFiles(projectPath: string): Promise<ClaudeMdFile[]> {
    try {
      return await apiCall<ClaudeMdFile[]>("find_claude_md_files", { projectPath });
    } catch (error) {
      console.error("Failed to find CLAUDE.md files:", error);
      throw error;
    }
  },

  /**
   * Reads a specific CLAUDE.md file
   * @param filePath - The absolute path to the file
   * @returns Promise resolving to the file content
   */
  async readClaudeMdFile(filePath: string): Promise<string> {
    try {
      return await apiCall<string>("read_claude_md_file", { filePath });
    } catch (error) {
      console.error("Failed to read CLAUDE.md file:", error);
      throw error;
    }
  },

  /**
   * Saves a specific CLAUDE.md file
   * @param filePath - The absolute path to the file
   * @param content - The new content for the file
   * @returns Promise resolving when the file is saved
   */
  async saveClaudeMdFile(filePath: string, content: string): Promise<string> {
    try {
      return await apiCall<string>("save_claude_md_file", { filePath, content });
    } catch (error) {
      console.error("Failed to save CLAUDE.md file:", error);
      throw error;
    }
  },

  // Agent API methods
  
  /**
   * Lists all CC agents
   * @returns Promise resolving to an array of agents
   */
  async listAgents(): Promise<Agent[]> {
    try {
      return await apiCall<Agent[]>('list_agents');
    } catch (error) {
      console.error("Failed to list agents:", error);
      throw error;
    }
  },

  /**
   * Lists agents for a specific project
   * @param projectId - The project ID to get agents for
   * @returns Promise resolving to array of agents in the project
   */
  async listProjectAgents(projectId: string): Promise<Agent[]> {
    try {
      return await apiCall<Agent[]>('list_project_agents', { projectId });
    } catch (error) {
      console.error("Failed to list project agents:", error);
      throw error;
    }
  },

  /**
   * Add an agent to a project
   * @param projectId - The project ID to add the agent to
   * @param agentId - The agent ID to add
   * @param projectPrompt - Optional project-specific prompt for the agent
   * @param gitRepo - Optional Git repository URL for this agent in the project
   * @param gitBranch - Optional Git branch for this agent in the project
   */
  async addAgentToProject(
    projectId: string,
    agentId: string,
    projectPrompt?: string,
    gitRepo?: string,
    gitBranch?: string,
  ): Promise<void> {
    try {
      await apiCall<void>('add_agent_to_project', {
        projectId,
        agentId,
        projectPrompt,
        gitRepo,
        gitBranch,
      });
    } catch (error) {
      console.error("Failed to add agent to project:", error);
      throw error;
    }
  },

  /**
   * Check if an agent belongs to any project
   * @param agentId - The agent ID to check
   * @returns Promise resolving to true if agent is in a project
   */
  async isAgentInProject(agentId: string): Promise<boolean> {
    try {
      return await apiCall<boolean>('is_agent_in_project', { agentId });
    } catch (error) {
      console.error("Failed to check agent project status:", error);
      throw error;
    }
  },

  /**
   * Update session_id for a project-agent relationship
   * @param projectAgentId - The project-agent relationship ID
   * @param sessionId - The session ID to set
   */
  async updateProjectAgentSession(projectAgentId: string, sessionId: string): Promise<void> {
    try {
      await apiCall<void>('update_project_agent_session', { projectAgentId, sessionId });
    } catch (error) {
      console.error("Failed to update project agent session:", error);
      throw error;
    }
  },

  /**
   * Get session_id for a project-agent relationship
   * @param projectAgentId - The project-agent relationship ID
   * @returns Promise resolving to the session ID or null
   */
  async getProjectAgentSession(projectAgentId: string): Promise<string | null> {
    try {
      return await apiCall<string | null>('get_project_agent_session', { projectAgentId });
    } catch (error) {
      console.error("Failed to get project agent session:", error);
      throw error;
    }
  },

  /**
   * Lists all teamlead agents
   * @returns Promise resolving to an array of teamlead agents
   */
  async listTeamleads(): Promise<Agent[]> {
    try {
      return await apiCall<Agent[]>('list_teamleads');
    } catch (error) {
      console.error("Failed to list teamleads:", error);
      throw error;
    }
  },

  /**
   * Lists all PM agents (role_type = 'pm')
   * @returns Promise resolving to an array of PM agents
   */
  async listPms(): Promise<Agent[]> {
    try {
      return await apiCall<Agent[]>('list_pms');
    } catch (error) {
      console.error("Failed to list PMs:", error);
      throw error;
    }
  },

  /**
   * Lists all teammates (alias for listTeamleads)
   * @returns Promise resolving to an array of teammate agents
   */
  async listTeammates(): Promise<Agent[]> {
    try {
      return await apiCall<Agent[]>('list_teamleads');
    } catch (error) {
      console.error("Failed to list teammates:", error);
      throw error;
    }
  },

  /**
   * Creates a new agent
   * @param name - The agent name
   * @param icon - The icon identifier
   * @param system_prompt - The system prompt for the agent
   * @param default_task - Optional default task
   * @param model - Optional model (defaults to 'sonnet')
   * @param hooks - Optional hooks configuration as JSON string
   * @returns Promise resolving to the created agent
   */
  async createAgent(
    name: string,
    icon: string,
    system_prompt: string,
    default_task?: string,
    model?: string,
    hooks?: string,
    settings?: string,
    role_type?: string,
    color?: string,
    nickname?: string,
    gender?: string,
    agent_type?: string,
    tools?: string,
    enable_file_read?: boolean,
    enable_file_write?: boolean,
    enable_network?: boolean
  ): Promise<Agent> {
    try {
      return await apiCall<Agent>('create_agent', {
        name,
        icon,
        color,
        nickname,
        gender,
        agentType: agent_type,
        systemPrompt: system_prompt,
        defaultTask: default_task,
        model,
        tools,
        enableFileRead: enable_file_read,
        enableFileWrite: enable_file_write,
        enableNetwork: enable_network,
        hooks,
        settings,
        roleType: role_type
      });
    } catch (error) {
      console.error("Failed to create agent:", error);
      throw error;
    }
  },

  /**
   * Updates an existing agent
   * @param id - The agent ID
   * @param name - The updated name
   * @param icon - The updated icon
   * @param system_prompt - The updated system prompt
   * @param default_task - Optional default task
   * @param model - Optional model
   * @param hooks - Optional hooks configuration as JSON string
   * @returns Promise resolving to the updated agent
   */
  async updateAgent(
    id: number | string,
    name: string,
    icon: string,
    system_prompt: string,
    default_task?: string,
    model?: string,
    hooks?: string,
    role_type?: string,
    gender?: string,
    nickname?: string,
    color?: string
  ): Promise<Agent> {
    try {
      return await apiCall<Agent>('update_agent', {
        id,
        name,
        icon,
        color,
        nickname,
        gender,
        systemPrompt: system_prompt,
        defaultTask: default_task,
        model,
        hooks,
        roleType: role_type
      });
    } catch (error) {
      console.error("Failed to update agent:", error);
      throw error;
    }
  },

  /**
   * Deletes an agent
   * @param id - The agent ID to delete
   * @returns Promise resolving when the agent is deleted
   */
  async deleteAgent(id: number): Promise<void> {
    try {
      return await apiCall('delete_agent', { id });
    } catch (error) {
      console.error("Failed to delete agent:", error);
      throw error;
    }
  },

  /**
   * Gets a single agent by ID
   * @param id - The agent ID
   * @returns Promise resolving to the agent
   */
  async getAgent(id: number): Promise<Agent> {
    try {
      return await apiCall<Agent>('get_agent', { id });
    } catch (error) {
      console.error("Failed to get agent:", error);
      throw error;
    }
  },

  /**
   * Exports a single agent to JSON format
   * @param id - The agent ID to export
   * @returns Promise resolving to the JSON string
   */
  async exportAgent(id: number): Promise<string> {
    try {
      return await apiCall<string>('export_agent', { id });
    } catch (error) {
      console.error("Failed to export agent:", error);
      throw error;
    }
  },

  /**
   * Imports an agent from JSON data
   * @param jsonData - The JSON string containing the agent export
   * @returns Promise resolving to the imported agent
   */
  async importAgent(jsonData: string): Promise<Agent> {
    try {
      return await apiCall<Agent>('import_agent', { jsonData });
    } catch (error) {
      console.error("Failed to import agent:", error);
      throw error;
    }
  },

  /**
   * Imports an agent from a file
   * @param filePath - The path to the JSON file
   * @returns Promise resolving to the imported agent
   */
  async importAgentFromFile(filePath: string): Promise<Agent> {
    try {
      return await apiCall<Agent>('import_agent_from_file', { filePath });
    } catch (error) {
      console.error("Failed to import agent from file:", error);
      throw error;
    }
  },

  /**
   * Executes an agent
   * @param agentId - The agent ID to execute
   * @param projectPath - The project path to run the agent in
   * @param task - The task description
   * @param model - Optional model override
   * @returns Promise resolving to the run ID when execution starts
   */
  async executeAgent(agentId: number, projectPath: string, task: string, model?: string): Promise<number> {
    try {
      return await apiCall<number>('execute_agent', { agentId, projectPath, task, model });
    } catch (error) {
      console.error("Failed to execute agent:", error);
      // Return a sentinel value to indicate error
      throw new Error(`Failed to execute agent: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Lists agent runs without metrics (basic info only)
   * @param agentId - Optional agent ID to filter runs
   * @returns Promise resolving to an array of agent runs
   */
  async listAgentRuns(agentId?: number): Promise<AgentRunWithMetrics[]> {
    try {
      return await apiCall<AgentRunWithMetrics[]>('list_agent_runs', { agentId });
    } catch (error) {
      console.error("Failed to list agent runs:", error);
      // Return empty array instead of throwing to prevent UI crashes
      return [];
    }
  },

  /**
   * Lists agent runs with metrics (includes token counts and duration)
   * @param agentId - Optional agent ID to filter runs
   * @returns Promise resolving to an array of agent runs with metrics
   */
  async listAgentRunsWithMetrics(agentId?: number): Promise<AgentRunWithMetrics[]> {
    try {
      return await apiCall<AgentRunWithMetrics[]>('list_agent_runs_with_metrics', { agentId });
    } catch (error) {
      console.error("Failed to list agent runs with metrics:", error);
      // Return empty array instead of throwing to prevent UI crashes
      return [];
    }
  },

  /**
   * Gets a single agent run by ID with metrics
   * @param id - The run ID
   * @returns Promise resolving to the agent run with metrics
   */
  async getAgentRun(id: number): Promise<AgentRunWithMetrics> {
    try {
      return await apiCall<AgentRunWithMetrics>('get_agent_run', { id });
    } catch (error) {
      console.error("Failed to get agent run:", error);
      throw new Error(`Failed to get agent run: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Gets a single agent run by ID with real-time metrics from JSONL
   * @param id - The run ID
   * @returns Promise resolving to the agent run with metrics
   */
  async getAgentRunWithRealTimeMetrics(id: number): Promise<AgentRunWithMetrics> {
    try {
      return await apiCall<AgentRunWithMetrics>('get_agent_run_with_real_time_metrics', { id });
    } catch (error) {
      console.error("Failed to get agent run with real-time metrics:", error);
      throw new Error(`Failed to get agent run with real-time metrics: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Lists all currently running agent sessions
   * @returns Promise resolving to list of running agent sessions
   */
  async listRunningAgentSessions(): Promise<AgentRun[]> {
    try {
      return await apiCall<AgentRun[]>('list_running_sessions');
    } catch (error) {
      console.error("Failed to list running agent sessions:", error);
      throw new Error(`Failed to list running agent sessions: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Kills a running agent session
   * @param runId - The run ID to kill
   * @returns Promise resolving to whether the session was successfully killed
   */
  async killAgentSession(runId: number): Promise<boolean> {
    try {
      return await apiCall<boolean>('kill_agent_session', { runId });
    } catch (error) {
      console.error("Failed to kill agent session:", error);
      throw new Error(`Failed to kill agent session: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Gets the status of a specific agent session
   * @param runId - The run ID to check
   * @returns Promise resolving to the session status or null if not found
   */
  async getSessionStatus(runId: number): Promise<string | null> {
    try {
      return await apiCall<string | null>('get_session_status', { runId });
    } catch (error) {
      console.error("Failed to get session status:", error);
      throw new Error(`Failed to get session status: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Cleanup finished processes and update their status
   * @returns Promise resolving to list of run IDs that were cleaned up
   */
  async cleanupFinishedProcesses(): Promise<number[]> {
    try {
      return await apiCall<number[]>('cleanup_finished_processes');
    } catch (error) {
      console.error("Failed to cleanup finished processes:", error);
      throw new Error(`Failed to cleanup finished processes: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Get real-time output for a running session (with live output fallback)
   * @param runId - The run ID to get output for
   * @returns Promise resolving to the current session output (JSONL format)
   */
  async getSessionOutput(runId: number): Promise<string> {
    try {
      return await apiCall<string>('get_session_output', { runId });
    } catch (error) {
      console.error("Failed to get session output:", error);
      throw new Error(`Failed to get session output: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Get live output directly from process stdout buffer
   * @param runId - The run ID to get live output for
   * @returns Promise resolving to the current live output
   */
  async getLiveSessionOutput(runId: number): Promise<string> {
    try {
      return await apiCall<string>('get_live_session_output', { runId });
    } catch (error) {
      console.error("Failed to get live session output:", error);
      throw new Error(`Failed to get live session output: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Start streaming real-time output for a running session
   * @param runId - The run ID to stream output for
   * @returns Promise that resolves when streaming starts
   */
  async streamSessionOutput(runId: number): Promise<void> {
    try {
      return await apiCall<void>('stream_session_output', { runId });
    } catch (error) {
      console.error("Failed to start streaming session output:", error);
      throw new Error(`Failed to start streaming session output: ${error instanceof Error ? error.message : 'Unknown error'}`);
    }
  },

  /**
   * Loads the JSONL history for a specific session, with optional pagination.
   *
   * @param limit          - max messages to return (default = all)
   * @param offsetFromEnd  - messages to skip from the END (0 = start from last message)
   *
   * Example: limit=20, offsetFromEnd=0  → last 20 messages
   *          limit=20, offsetFromEnd=20 → the 20 messages before that (older page)
   */
  async loadSessionHistory(
    sessionId: string,
    projectId: string,
    limit?: number,
    offsetFromEnd?: number,
  ): Promise<{ messages: any[]; total_count: number; has_more: boolean }> {
    return apiCall("load_session_history", { sessionId, projectId, limit, offsetFromEnd });
  },

  /**
   * Loads the JSONL history for a specific agent session
   * Similar to loadSessionHistory but searches across all project directories
   * @param sessionId - The session ID (UUID)
   * @returns Promise resolving to array of session messages
   */
  async loadAgentSessionHistory(sessionId: string): Promise<any[]> {
    try {
      return await apiCall<any[]>('load_agent_session_history', { sessionId });
    } catch (error) {
      console.error("Failed to load agent session history:", error);
      throw error;
    }
  },

  /**
   * Executes a new interactive Claude Code session with streaming output
   * Tries to reuse existing process first (for the same project), falls back to starting new one
   */
  async executeClaudeCode(projectPath: string, prompt: string, model: string): Promise<void> {
    return apiCall("send_to_claude_session", { projectPath, sessionId: null, prompt, model });
  },

  /**
   * Continues an existing Claude Code conversation with streaming output (-c flag)
   * Uses the continue_claude_code command which passes -c to the claude binary
   */
  async continueClaudeCode(projectPath: string, prompt: string, model: string): Promise<void> {
    return apiCall("continue_claude_code", { projectPath, prompt, model });
  },

  /**
   * Resumes an existing Claude Code session by ID with streaming output
   * Tries to reuse existing process first, falls back to starting new one
   */
  async resumeClaudeCode(projectPath: string, sessionId: string, prompt: string, model: string): Promise<void> {
    return apiCall("send_to_claude_session", { projectPath, sessionId, prompt, model });
  },

  /**
   * Cancels the currently running Claude Code execution
   * @param sessionId - Optional session ID to cancel a specific session
   */
  async cancelClaudeExecution(sessionId?: string): Promise<void> {
    return apiCall("cancel_claude_execution", { sessionId });
  },

  /**
   * Lists all currently running Claude sessions
   * @returns Promise resolving to list of running Claude sessions
   */
  async listRunningClaudeSessions(): Promise<any[]> {
    return apiCall("list_running_claude_sessions");
  },

  /**
   * Gets live output from a Claude session
   * @param sessionId - The session ID to get output for
   * @returns Promise resolving to the current live output
   */
  async getClaudeSessionOutput(sessionId: string): Promise<string> {
    return apiCall("get_claude_session_output", { sessionId });
  },

  /**
   * Lists files and directories in a given path
   */
  async listDirectoryContents(directoryPath: string): Promise<FileEntry[]> {
    return apiCall("list_directory_contents", { directoryPath });
  },

  /**
   * Searches for files and directories matching a pattern
   */
  async searchFiles(basePath: string, query: string): Promise<FileEntry[]> {
    return apiCall("search_files", { basePath, query });
  },

  /**
   * Gets overall usage statistics
   * @returns Promise resolving to usage statistics
   */
  async getUsageStats(): Promise<UsageStats> {
    try {
      return await apiCall<UsageStats>("get_usage_stats");
    } catch (error) {
      console.error("Failed to get usage stats:", error);
      throw error;
    }
  },

  /**
   * Gets usage statistics filtered by date range
   * @param startDate - Start date (ISO format)
   * @param endDate - End date (ISO format)
   * @returns Promise resolving to usage statistics
   */
  async getUsageByDateRange(startDate: string, endDate: string): Promise<UsageStats> {
    try {
      return await apiCall<UsageStats>("get_usage_by_date_range", { startDate, endDate });
    } catch (error) {
      console.error("Failed to get usage by date range:", error);
      throw error;
    }
  },

  /**
   * Gets usage statistics grouped by session
   * @param since - Optional start date (YYYYMMDD)
   * @param until - Optional end date (YYYYMMDD)
   * @param order - Optional sort order ('asc' or 'desc')
   * @returns Promise resolving to an array of session usage data
   */
  async getSessionStats(
    since?: string,
    until?: string,
    order?: "asc" | "desc"
  ): Promise<ProjectUsage[]> {
    try {
      return await apiCall<ProjectUsage[]>("get_session_stats", {
        since,
        until,
        order,
      });
    } catch (error) {
      console.error("Failed to get session stats:", error);
      throw error;
    }
  },

  /**
   * Gets detailed usage entries with optional filtering
   * @param limit - Optional limit for number of entries
   * @returns Promise resolving to array of usage entries
   */
  async getUsageDetails(limit?: number): Promise<UsageEntry[]> {
    try {
      return await apiCall<UsageEntry[]>("get_usage_details", { limit });
    } catch (error) {
      console.error("Failed to get usage details:", error);
      throw error;
    }
  },

  /**
   * Creates a checkpoint for the current session state
   */
  async createCheckpoint(
    sessionId: string,
    projectId: string,
    projectPath: string,
    messageIndex?: number,
    description?: string
  ): Promise<CheckpointResult> {
    return apiCall("create_checkpoint", {
      sessionId,
      projectId,
      projectPath,
      messageIndex,
      description
    });
  },

  /**
   * Restores a session to a specific checkpoint
   */
  async restoreCheckpoint(
    checkpointId: string,
    sessionId: string,
    projectId: string,
    projectPath: string
  ): Promise<CheckpointResult> {
    return apiCall("restore_checkpoint", {
      checkpointId,
      sessionId,
      projectId,
      projectPath
    });
  },

  /**
   * Lists all checkpoints for a session
   */
  async listCheckpoints(
    sessionId: string,
    projectId: string,
    projectPath: string
  ): Promise<Checkpoint[]> {
    return apiCall("list_checkpoints", {
      sessionId,
      projectId,
      projectPath
    });
  },

  /**
   * Forks a new timeline branch from a checkpoint
   */
  async forkFromCheckpoint(
    checkpointId: string,
    sessionId: string,
    projectId: string,
    projectPath: string,
    newSessionId: string,
    description?: string
  ): Promise<CheckpointResult> {
    return apiCall("fork_from_checkpoint", {
      checkpointId,
      sessionId,
      projectId,
      projectPath,
      newSessionId,
      description
    });
  },

  /**
   * Gets the timeline for a session
   */
  async getSessionTimeline(
    sessionId: string,
    projectId: string,
    projectPath: string
  ): Promise<SessionTimeline> {
    return apiCall("get_session_timeline", {
      sessionId,
      projectId,
      projectPath
    });
  },

  /**
   * Updates checkpoint settings for a session
   */
  async updateCheckpointSettings(
    sessionId: string,
    projectId: string,
    projectPath: string,
    autoCheckpointEnabled: boolean,
    checkpointStrategy: CheckpointStrategy
  ): Promise<void> {
    return apiCall("update_checkpoint_settings", {
      sessionId,
      projectId,
      projectPath,
      autoCheckpointEnabled,
      checkpointStrategy
    });
  },

  /**
   * Gets diff between two checkpoints
   */
  async getCheckpointDiff(
    fromCheckpointId: string,
    toCheckpointId: string,
    sessionId: string,
    projectId: string
  ): Promise<CheckpointDiff> {
    try {
      return await apiCall<CheckpointDiff>("get_checkpoint_diff", {
        fromCheckpointId,
        toCheckpointId,
        sessionId,
        projectId
      });
    } catch (error) {
      console.error("Failed to get checkpoint diff:", error);
      throw error;
    }
  },

  /**
   * Tracks a message for checkpointing
   */
  async trackCheckpointMessage(
    sessionId: string,
    projectId: string,
    projectPath: string,
    message: string
  ): Promise<void> {
    try {
      await apiCall("track_checkpoint_message", {
        sessionId,
        projectId,
        projectPath,
        message
      });
    } catch (error) {
      console.error("Failed to track checkpoint message:", error);
      throw error;
    }
  },

  /**
   * Checks if auto-checkpoint should be triggered
   */
  async checkAutoCheckpoint(
    sessionId: string,
    projectId: string,
    projectPath: string,
    message: string
  ): Promise<boolean> {
    try {
      return await apiCall<boolean>("check_auto_checkpoint", {
        sessionId,
        projectId,
        projectPath,
        message
      });
    } catch (error) {
      console.error("Failed to check auto checkpoint:", error);
      throw error;
    }
  },

  /**
   * Triggers cleanup of old checkpoints
   */
  async cleanupOldCheckpoints(
    sessionId: string,
    projectId: string,
    projectPath: string,
    keepCount: number
  ): Promise<number> {
    try {
      return await apiCall<number>("cleanup_old_checkpoints", {
        sessionId,
        projectId,
        projectPath,
        keepCount
      });
    } catch (error) {
      console.error("Failed to cleanup old checkpoints:", error);
      throw error;
    }
  },

  /**
   * Gets checkpoint settings for a session
   */
  async getCheckpointSettings(
    sessionId: string,
    projectId: string,
    projectPath: string
  ): Promise<{
    auto_checkpoint_enabled: boolean;
    checkpoint_strategy: CheckpointStrategy;
    total_checkpoints: number;
    current_checkpoint_id?: string;
  }> {
    try {
      return await apiCall("get_checkpoint_settings", {
        sessionId,
        projectId,
        projectPath
      });
    } catch (error) {
      console.error("Failed to get checkpoint settings:", error);
      throw error;
    }
  },

  /**
   * Clears checkpoint manager for a session (cleanup on session end)
   */
  async clearCheckpointManager(sessionId: string): Promise<void> {
    try {
      await apiCall("clear_checkpoint_manager", { sessionId });
    } catch (error) {
      console.error("Failed to clear checkpoint manager:", error);
      throw error;
    }
  },

  /**
   * Tracks a batch of messages for a session for checkpointing
   */
  trackSessionMessages: (
    sessionId: string, 
    projectId: string, 
    projectPath: string, 
    messages: string[]
  ): Promise<void> =>
    apiCall("track_session_messages", { sessionId, projectId, projectPath, messages }),

  /**
   * Adds a new MCP server
   */
  async mcpAdd(
    name: string,
    transport: string,
    command?: string,
    args: string[] = [],
    env: Record<string, string> = {},
    url?: string,
    scope: string = "local"
  ): Promise<AddServerResult> {
    try {
      return await apiCall<AddServerResult>("mcp_add", {
        name,
        transport,
        command,
        args,
        env,
        url,
        scope
      });
    } catch (error) {
      console.error("Failed to add MCP server:", error);
      throw error;
    }
  },

  /**
   * Lists all configured MCP servers
   */
  async mcpList(): Promise<MCPServer[]> {
    try {
      console.log("API: Calling mcp_list...");
      const result = await apiCall<MCPServer[]>("mcp_list");
      console.log("API: mcp_list returned:", result);
      return result;
    } catch (error) {
      console.error("API: Failed to list MCP servers:", error);
      throw error;
    }
  },

  /**
   * Gets details for a specific MCP server
   */
  async mcpGet(name: string): Promise<MCPServer> {
    try {
      return await apiCall<MCPServer>("mcp_get", { name });
    } catch (error) {
      console.error("Failed to get MCP server:", error);
      throw error;
    }
  },

  /**
   * Removes an MCP server
   */
  async mcpRemove(name: string): Promise<string> {
    try {
      return await apiCall<string>("mcp_remove", { name });
    } catch (error) {
      console.error("Failed to remove MCP server:", error);
      throw error;
    }
  },

  /**
   * Adds an MCP server from JSON configuration
   */
  async mcpAddJson(name: string, jsonConfig: string, scope: string = "local"): Promise<AddServerResult> {
    try {
      return await apiCall<AddServerResult>("mcp_add_json", { name, jsonConfig, scope });
    } catch (error) {
      console.error("Failed to add MCP server from JSON:", error);
      throw error;
    }
  },

  /**
   * Imports MCP servers from Claude Desktop
   */
  async mcpAddFromClaudeDesktop(scope: string = "local"): Promise<ImportResult> {
    try {
      return await apiCall<ImportResult>("mcp_add_from_claude_desktop", { scope });
    } catch (error) {
      console.error("Failed to import from Claude Desktop:", error);
      throw error;
    }
  },

  /**
   * Starts Claude Code as an MCP server
   */
  async mcpServe(): Promise<string> {
    try {
      return await apiCall<string>("mcp_serve");
    } catch (error) {
      console.error("Failed to start MCP server:", error);
      throw error;
    }
  },

  /**
   * Tests connection to an MCP server
   */
  async mcpTestConnection(name: string): Promise<string> {
    try {
      return await apiCall<string>("mcp_test_connection", { name });
    } catch (error) {
      console.error("Failed to test MCP connection:", error);
      throw error;
    }
  },

  /**
   * Resets project-scoped server approval choices
   */
  async mcpResetProjectChoices(): Promise<string> {
    try {
      return await apiCall<string>("mcp_reset_project_choices");
    } catch (error) {
      console.error("Failed to reset project choices:", error);
      throw error;
    }
  },

  /**
   * Gets the status of MCP servers
   */
  async mcpGetServerStatus(): Promise<Record<string, ServerStatus>> {
    try {
      return await apiCall<Record<string, ServerStatus>>("mcp_get_server_status");
    } catch (error) {
      console.error("Failed to get server status:", error);
      throw error;
    }
  },

  /**
   * Reads .mcp.json from the current project
   */
  async mcpReadProjectConfig(projectPath: string): Promise<MCPProjectConfig> {
    try {
      return await apiCall<MCPProjectConfig>("mcp_read_project_config", { projectPath });
    } catch (error) {
      console.error("Failed to read project MCP config:", error);
      throw error;
    }
  },

  /**
   * Saves .mcp.json to the current project
   */
  async mcpSaveProjectConfig(projectPath: string, config: MCPProjectConfig): Promise<string> {
    try {
      return await apiCall<string>("mcp_save_project_config", { projectPath, config });
    } catch (error) {
      console.error("Failed to save project MCP config:", error);
      throw error;
    }
  },

  /**
   * Get the stored Claude binary path from settings
   * @returns Promise resolving to the path if set, null otherwise
   */
  async getClaudeBinaryPath(): Promise<string | null> {
    try {
      return await apiCall<string | null>("get_claude_binary_path");
    } catch (error) {
      console.error("Failed to get Claude binary path:", error);
      throw error;
    }
  },

  /**
   * Set the Claude binary path in settings
   * @param path - The absolute path to the Claude binary
   * @returns Promise resolving when the path is saved
   */
  async setClaudeBinaryPath(path: string): Promise<void> {
    try {
      return await apiCall<void>("set_claude_binary_path", { path });
    } catch (error) {
      console.error("Failed to set Claude binary path:", error);
      throw error;
    }
  },

  /**
   * List all available Claude installations on the system
   * @returns Promise resolving to an array of Claude installations
   */
  async listClaudeInstallations(): Promise<ClaudeInstallation[]> {
    try {
      return await apiCall<ClaudeInstallation[]>("list_claude_installations");
    } catch (error) {
      console.error("Failed to list Claude installations:", error);
      throw error;
    }
  },

  // Storage API methods

  /**
   * Lists all tables in the SQLite database
   * @returns Promise resolving to an array of table information
   */
  async storageListTables(): Promise<any[]> {
    try {
      return await apiCall<any[]>("storage_list_tables");
    } catch (error) {
      console.error("Failed to list tables:", error);
      throw error;
    }
  },

  /**
   * Reads table data with pagination
   * @param tableName - Name of the table to read
   * @param page - Page number (1-indexed)
   * @param pageSize - Number of rows per page
   * @param searchQuery - Optional search query
   * @returns Promise resolving to table data with pagination info
   */
  async storageReadTable(
    tableName: string,
    page: number,
    pageSize: number,
    searchQuery?: string
  ): Promise<any> {
    try {
      return await apiCall<any>("storage_read_table", {
        tableName,
        page,
        pageSize,
        searchQuery,
      });
    } catch (error) {
      console.error("Failed to read table:", error);
      throw error;
    }
  },

  /**
   * Updates a row in a table
   * @param tableName - Name of the table
   * @param primaryKeyValues - Map of primary key column names to values
   * @param updates - Map of column names to new values
   * @returns Promise resolving when the row is updated
   */
  async storageUpdateRow(
    tableName: string,
    primaryKeyValues: Record<string, any>,
    updates: Record<string, any>
  ): Promise<void> {
    try {
      return await apiCall<void>("storage_update_row", {
        tableName,
        primaryKeyValues,
        updates,
      });
    } catch (error) {
      console.error("Failed to update row:", error);
      throw error;
    }
  },

  /**
   * Deletes a row from a table
   * @param tableName - Name of the table
   * @param primaryKeyValues - Map of primary key column names to values
   * @returns Promise resolving when the row is deleted
   */
  async storageDeleteRow(
    tableName: string,
    primaryKeyValues: Record<string, any>
  ): Promise<void> {
    try {
      return await apiCall<void>("storage_delete_row", {
        tableName,
        primaryKeyValues,
      });
    } catch (error) {
      console.error("Failed to delete row:", error);
      throw error;
    }
  },

  /**
   * Deletes multiple rows from a table (batch operation)
   * @param tableName - Name of the table
   * @param primaryKeyValuesArray - Array of primary key value maps
   * @returns Promise resolving to the number of deleted rows
   */
  async storageDeleteRows(
    tableName: string,
    primaryKeyValuesArray: Record<string, any>[]
  ): Promise<number> {
    try {
      return await apiCall<number>("storage_delete_rows", {
        tableName,
        primaryKeyValuesArray,
      });
    } catch (error) {
      console.error("Failed to delete rows:", error);
      throw error;
    }
  },

  /**
   * Inserts a new row into a table
   * @param tableName - Name of the table
   * @param values - Map of column names to values
   * @returns Promise resolving to the last insert row ID
   */
  async storageInsertRow(
    tableName: string,
    values: Record<string, any>
  ): Promise<number> {
    try {
      return await apiCall<number>("storage_insert_row", {
        tableName,
        values,
      });
    } catch (error) {
      console.error("Failed to insert row:", error);
      throw error;
    }
  },

  /**
   * Executes a raw SQL query
   * @param query - SQL query string
   * @returns Promise resolving to query result
   */
  async storageExecuteSql(query: string): Promise<any> {
    try {
      return await apiCall<any>("storage_execute_sql", { query });
    } catch (error) {
      console.error("Failed to execute SQL:", error);
      throw error;
    }
  },

  /**
   * Resets the entire database
   * @returns Promise resolving when the database is reset
   */
  async storageResetDatabase(): Promise<void> {
    try {
      return await apiCall<void>("storage_reset_database");
    } catch (error) {
      console.error("Failed to reset database:", error);
      throw error;
    }
  },

  /** Rows from `providers` table */
  async listProviders(): Promise<LlmProviderRow[]> {
    return await apiCall<LlmProviderRow[]>("list_providers");
  },

  async upsertProvider(args: {
    id?: string;
    name: string;
    config: LlmProviderConfigPayload;
  }): Promise<LlmProviderRow> {
    return await apiCall<LlmProviderRow>("upsert_provider", args);
  },

  async deleteProvider(id: string): Promise<void> {
    return await apiCall<void>("delete_provider", { id });
  },

  // Theme settings helpers

  /**
   * Gets a setting from the app_settings table
   * @param key - The setting key to retrieve
   * @returns Promise resolving to the setting value or null if not found
   */
  async getSetting(key: string): Promise<string | null> {
    try {
      // Fast path: check localStorage mirror to avoid startup flicker
      if (typeof window !== 'undefined' && 'localStorage' in window) {
        const cached = window.localStorage.getItem(`app_setting:${key}`);
        if (cached !== null) {
          return cached;
        }
      }
      // Use storageReadTable to safely query the app_settings table
      const result = await this.storageReadTable('app_settings', 1, 1000);
      const setting = result?.data?.find((row: any) => row.key === key);
      return setting?.value || null;
    } catch (error) {
      console.error(`Failed to get setting ${key}:`, error);
      return null;
    }
  },

  /**
   * Saves a setting to the app_settings table (insert or update)
   * @param key - The setting key
   * @param value - The setting value
   * @returns Promise resolving when the setting is saved
   */
  async saveSetting(key: string, value: string): Promise<void> {
    try {
      // Mirror to localStorage for instant availability on next startup
      if (typeof window !== 'undefined' && 'localStorage' in window) {
        try {
          window.localStorage.setItem(`app_setting:${key}`, value);
        } catch (_ignore) {
          // best-effort; continue to persist in DB
        }
      }
      // Try to update first
      try {
        await this.storageUpdateRow(
          'app_settings',
          { key },
          { value }
        );
      } catch (updateError) {
        // If update fails (row doesn't exist), insert new row
        await this.storageInsertRow('app_settings', { key, value });
      }
    } catch (error) {
      console.error(`Failed to save setting ${key}:`, error);
      throw error;
    }
  },

  /**
   * Get hooks configuration for a specific scope
   * @param scope - The configuration scope: 'user', 'project', or 'local'
   * @param projectPath - Project path (required for project and local scopes)
   * @returns Promise resolving to the hooks configuration
   */
  async getHooksConfig(scope: 'user' | 'project' | 'local', projectPath?: string): Promise<HooksConfiguration> {
    try {
      return await apiCall<HooksConfiguration>("get_hooks_config", { scope, projectPath });
    } catch (error) {
      console.error("Failed to get hooks config:", error);
      throw error;
    }
  },

  /**
   * Update hooks configuration for a specific scope
   * @param scope - The configuration scope: 'user', 'project', or 'local'
   * @param hooks - The hooks configuration to save
   * @param projectPath - Project path (required for project and local scopes)
   * @returns Promise resolving to success message
   */
  async updateHooksConfig(
    scope: 'user' | 'project' | 'local',
    hooks: HooksConfiguration,
    projectPath?: string
  ): Promise<string> {
    try {
      return await apiCall<string>("update_hooks_config", { scope, projectPath, hooks });
    } catch (error) {
      console.error("Failed to update hooks config:", error);
      throw error;
    }
  },

  /**
   * Validate a hook command syntax
   * @param command - The shell command to validate
   * @returns Promise resolving to validation result
   */
  async validateHookCommand(command: string): Promise<{ valid: boolean; message: string }> {
    try {
      return await apiCall<{ valid: boolean; message: string }>("validate_hook_command", { command });
    } catch (error) {
      console.error("Failed to validate hook command:", error);
      throw error;
    }
  },

  /**
   * Get merged hooks configuration (respecting priority)
   * @param projectPath - The project path
   * @returns Promise resolving to merged hooks configuration
   */
  async getMergedHooksConfig(projectPath: string): Promise<HooksConfiguration> {
    try {
      const [userHooks, projectHooks, localHooks] = await Promise.all([
        this.getHooksConfig('user'),
        this.getHooksConfig('project', projectPath),
        this.getHooksConfig('local', projectPath)
      ]);

      // Import HooksManager for merging
      const { HooksManager } = await import('@/lib/hooksManager');
      return HooksManager.mergeConfigs(userHooks, projectHooks, localHooks);
    } catch (error) {
      console.error("Failed to get merged hooks config:", error);
      throw error;
    }
  },

  // Slash Commands API methods

  /**
   * Lists all available slash commands
   * @param projectPath - Optional project path to include project-specific commands
   * @returns Promise resolving to array of slash commands
   */
  async slashCommandsList(projectPath?: string): Promise<SlashCommand[]> {
    try {
      return await apiCall<SlashCommand[]>("slash_commands_list", { projectPath });
    } catch (error) {
      console.error("Failed to list slash commands:", error);
      throw error;
    }
  },

  /**
   * Gets a single slash command by ID
   * @param commandId - Unique identifier of the command
   * @returns Promise resolving to the slash command
   */
  async slashCommandGet(commandId: string): Promise<SlashCommand> {
    try {
      return await apiCall<SlashCommand>("slash_command_get", { commandId });
    } catch (error) {
      console.error("Failed to get slash command:", error);
      throw error;
    }
  },

  /**
   * Creates or updates a slash command
   * @param scope - Command scope: "project" or "user"
   * @param name - Command name (without prefix)
   * @param namespace - Optional namespace for organization
   * @param content - Markdown content of the command
   * @param description - Optional description
   * @param allowedTools - List of allowed tools for this command
   * @param projectPath - Required for project scope commands
   * @returns Promise resolving to the saved command
   */
  async slashCommandSave(
    scope: string,
    name: string,
    namespace: string | undefined,
    content: string,
    description: string | undefined,
    allowedTools: string[],
    projectPath?: string
  ): Promise<SlashCommand> {
    try {
      return await apiCall<SlashCommand>("slash_command_save", {
        scope,
        name,
        namespace,
        content,
        description,
        allowedTools,
        projectPath
      });
    } catch (error) {
      console.error("Failed to save slash command:", error);
      throw error;
    }
  },

  /**
   * Deletes a slash command
   * @param commandId - Unique identifier of the command to delete
   * @param projectPath - Optional project path for deleting project commands
   * @returns Promise resolving to deletion message
   */
  async slashCommandDelete(commandId: string, projectPath?: string): Promise<string> {
    try {
      return await apiCall<string>("slash_command_delete", { commandId, projectPath });
    } catch (error) {
      console.error("Failed to delete slash command:", error);
      throw error;
    }
  },

  /**
   * Send a message to a project (dispatch to target agent or TeamLead)
   * @param projectId - The project ID
   * @param content - Message content (can include @username for targeting specific agents)
   * @param sender - Sender ID (typically "user")
   * @param senderName - Sender display name
   * @returns Promise resolving to the sent message
   */
  async sendMessage(
    projectId: string,
    content: string,
    sender: string = "user",
    senderName: string = "You"
  ): Promise<Message> {
    try {
      return await apiCall<Message>("send_message", {
        projectId,
        content,
        sender,
        senderName,
      });
    } catch (error) {
      console.error("Failed to send message:", error);
      throw error;
    }
  },

  /**
   * Start the resident teammate process for a project member (registry key = `project_agent_id`).
   */
  async startTeammateAgent(
    projectAgentId: string,
    agentId: string,
    projectPath: string,
    projectId: string,
    model?: string,
  ): Promise<string> {
    try {
      return await apiCall<string>("start_teammate_agent", {
        projectAgentId,
        agentId,
        projectPath,
        projectId,
        model,
      });
    } catch (error) {
      console.error("Failed to start teammate agent:", error);
      throw error;
    }
  },

  /**
   * Send a tool_result to a running teammate (or task subagent) stdin — used for `AskUserQuestion` UI answers.
   * @param sessionId - Registry stdin target: main teammate `project_agent_id`, or task subagent `task:{project_agent_id}:{task_id}`. Prefer `getVibeTeammateRunIdFromJsonContent(msg.json_content)` when present so answers reach the process that issued the tool call.
   * @param toolUseId - Tool use id from the assistant message (`tool_use.id`)
   * @param resultContent - JSON string: `{ "questions": [...], "answers": { "<question>": "<label>" } }`
   */
  async submitTeammateToolResult(
    projectId: string,
    sessionId: string,
    toolUseId: string,
    resultContent: string,
    isError: boolean = false
  ): Promise<Message | null> {
    try {
      return await apiCall<Message | null>("submit_teammate_tool_result", {
        projectId,
        sessionId,
        toolUseId,
        resultContent,
        isError,
      });
    } catch (error) {
      console.error("Failed to submit teammate tool result:", error);
      throw error;
    }
  },

  async getAnsweredToolUses(projectId: string): Promise<AnsweredToolUseRecord[]> {
    try {
      return await apiCall<AnsweredToolUseRecord[]>("get_answered_tool_uses", {
        projectId,
      });
    } catch (error) {
      console.error("Failed to load answered tool uses:", error);
      throw error;
    }
  },

  /**
   * Get messages for a project, with optional cursor-based pagination.
   *
   * @param projectId       - The project ID
   * @param limit           - Max messages to return (default 50)
   * @param beforeCreatedAt - Only return messages older than this timestamp (cursor for next page)
   *
   * Returns the last N messages in chronological order.
   * Use `oldest_created_at` from the response as `beforeCreatedAt` for the next page.
   */
  async getMessages(
    projectId: string,
    limit?: number,
    beforeCreatedAt?: string,
  ): Promise<{ messages: Message[]; has_more: boolean; oldest_created_at: string | null }> {
    try {
      return await apiCall("get_messages", { projectId, limit, beforeCreatedAt });
    } catch (error) {
      console.error("Failed to get messages:", error);
      throw error;
    }
  },

  /**
   * Get token usage stats for a preset (review-analysis) project, aggregated by role.
   */
  async getPresetProjectTokenUsage(projectId: string): Promise<PresetProjectTokenUsage> {
    try {
      return await apiCall<PresetProjectTokenUsage>("get_preset_project_token_usage", { projectId });
    } catch (error) {
      console.error("Failed to get preset project token usage:", error);
      throw error;
    }
  },

  /**
   * Save a message response from an agent
   * @param projectId - The project ID
   * @param runId - The agent run ID
   * @param content - Response content
   * @param messageType - Message type ("thinking" or "response")
   * @returns Promise resolving to the saved message
   */
  async saveMessageResponse(
    projectId: string,
    runId: string,
    content: string,
    messageType: string
  ): Promise<Message> {
    try {
      return await apiCall<Message>("save_message_response", {
        projectId,
        runId,
        content,
        messageType,
      });
    } catch (error) {
      console.error("Failed to save message response:", error);
      throw error;
    }
  },

  /**
   * Generate a random English name
   * @param gender - Optional gender filter ("男" or "女")
   * @returns Promise resolving to a random EnglishName
   */
  async getRandomEnglishName(gender?: string): Promise<EnglishName> {
    try {
      return await apiCall<EnglishName>("cmd_random_english_name", { gender });
    } catch (error) {
      console.error("Failed to get random English name:", error);
      // Fallback: return a default name if API fails
      return { zh: "詹姆斯", en: "James", gender: "男" };
    }
  },

  /**
   * Get a random color
   * @returns Promise resolving to a random hex color
   */
  async getRandomColor(): Promise<string> {
    try {
      return await apiCall<string>("cmd_get_random_color");
    } catch (error) {
      console.error("Failed to get random color:", error);
      return "#4ECDC4"; // Default fallback
    }
  },

  /**
   * Get the status of all project members' processes
   * @param projectId - The project ID
   * @returns Promise resolving to list of member process statuses
   */
  async getProjectMemberStatuses(projectId: string): Promise<MemberProcessStatus[]> {
    try {
      return await apiCall<MemberProcessStatus[]>("get_project_member_statuses", { projectId });
    } catch (error) {
      console.error("Failed to get project member statuses:", error);
      return [];
    }
  },

  // ── Task Kanban Board ────────────────────────────────────────────────────

  /** List tasks for a project. Completed tasks limited to 10 unless includeCompletedAll=true. */
  async listTasks(projectId: string, includeCompletedAll?: boolean): Promise<Task[]> {
    return apiCall<Task[]>("list_tasks", { projectId, includeCompletedAll });
  },

  /** Create a new task (default status: draft). */
  async createTask(params: {
    projectId: string;
    title: string;
    description?: string;
    roleType?: string;
    taskType?: string;
    parentTaskId?: string;
  }): Promise<Task> {
    return apiCall<Task>("create_task", {
      projectId: params.projectId,
      title: params.title,
      description: params.description,
      roleType: params.roleType,
      taskType: params.taskType,
      parentTaskId: params.parentTaskId,
    });
  },

  /** Update a task's content. Only allowed for draft/open/interrupted status. */
  async updateTask(params: {
    taskId: string;
    title?: string;
    description?: string;
    roleType?: string;
  }): Promise<Task> {
    return apiCall<Task>("update_task", {
      taskId: params.taskId,
      title: params.title,
      description: params.description,
      roleType: params.roleType,
    });
  },

  /** Delete a task. Only allowed for draft/interrupted status. */
  async deleteTask(taskId: string): Promise<void> {
    return apiCall<void>("delete_task", { taskId });
  },

  /** Confirm a task: draft/interrupted → open. Triggers auto-assignment. */
  async confirmTask(taskId: string): Promise<Task> {
    return apiCall<Task>("confirm_task", { taskId });
  },

  /** Interrupt a running task. Sends SIGINT and optionally rolls back checkpoint. */
  async interruptTask(taskId: string): Promise<Task> {
    return apiCall<Task>("interrupt_task", { taskId });
  },

  /** Manually move a task to a different status. */
  async moveTask(taskId: string, newStatus: TaskStatus): Promise<Task> {
    return apiCall<Task>("move_task", { taskId, newStatus });
  },

  /** Mark QA testing as passed or failed. */
  async completeTesting(params: {
    taskId: string;
    passed: boolean;
    bugDescription?: string;
  }): Promise<Task> {
    return apiCall<Task>("complete_testing", {
      taskId: params.taskId,
      passed: params.passed,
      bugDescription: params.bugDescription,
    });
  },

  /** Batch confirm all draft tasks in a project → open. Triggers auto-assignment. */
  async batchConfirmTasks(projectId: string): Promise<Task[]> {
    return apiCall<Task[]>("batch_confirm_tasks", { projectId });
  },

  /** Manually assign a task to a specific project agent. */
  async assignTask(taskId: string, projectAgentId: string): Promise<Task> {
    return apiCall<Task>("assign_task", { taskId, projectAgentId });
  },

  /** Trigger message parsing for a 【技术拆分】 message. Returns number of tasks created. */
  async triggerParseTasks(params: {
    projectId: string;
    messageId: string;
    messageContent: string;
  }): Promise<number> {
    return apiCall<number>("trigger_parse_tasks", {
      projectId: params.projectId,
      messageId: params.messageId,
      messageContent: params.messageContent,
    });
  },

  // ── GSDT (Get Shit Done Team) ──────────────────────────────────────────────

  /** List GSDT plans for a project (from .planning/phases) merged with gsd_assignments status. */
  async listGsdtPlans(projectId: string): Promise<GsdtPlanWithAssignment[]> {
    return apiCall<GsdtPlanWithAssignment[]>("list_gsdt_plans", { projectId });
  },

  /** Enqueue a phase for execution: insert open assignments for wave-1 plans without SUMMARY. */
  async gsdtExecutePhase(projectId: string, phaseNumber: string): Promise<GsdtExecutePhaseResult> {
    return apiCall<GsdtExecutePhaseResult>("gsdt_execute_phase", { projectId, phaseNumber });
  },

  /** 获取所有未完成的 GSDT 会话（用于 App 启动时恢复） */
  async getUnfinishedGsdtSessions(): Promise<UnfinishedGsdtSession[]> {
    return apiCall<UnfinishedGsdtSession[]>("get_unfinished_gsdt_sessions", {});
  },

  /** 清除 GSDT 任务状态（用于恢复时重置） */
  async clearGsdtSession(projectId: string, planId: string): Promise<void> {
    return apiCall<void>("clear_gsdt_session", { projectId, planId });
  },

  /** 为已有项目开启/关闭 GSDT（`gsdt_enabled`）；开启后会在后台向 `working_dir` 安装 GSDT。 */
  async setProjectGsdtEnabled(projectId: string, gsdtEnabled: boolean): Promise<void> {
    return apiCall<void>("storage_set_project_gsdt_enabled", {
      projectId,
      gsdtEnabled,
    });
  },

};
