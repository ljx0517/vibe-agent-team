import React, { useEffect, useMemo, useRef, useState } from 'react';
import { motion } from 'framer-motion';
import { listen } from '@tauri-apps/api/event';
import {
  MessageSquare, Smile, Scissors, Image, FileVideo,
  ListTodo, FolderPlus, MoreHorizontal, Zap, BookOpen, Sparkles, Info,
  AlertCircle, ChevronDown, ChevronUp, Coins, ArrowDownUp,
} from 'lucide-react';
import { Loader2 } from 'lucide-react';
import { cn } from '@/lib/utils';
import { ScrollArea } from '@/components/ui/scroll-area';
import { Avatar } from './Avatar';
import { FloatingPromptInput } from './FloatingPromptInput';
import { ThinkingWidget } from './ToolWidgets';
import {
  api,
  type Message,
  type ClaudeContentBlock,
  type ClaudeToolUseBlock,
  type PresetProjectTokenUsage,
  parseClaudeContent,
} from '@/lib/api';
import {
  buildAnsweredToolUseMap,
  buildAskUserAnswerKey,
  buildAskUserQuestionPayload,
  describeAskUserAnsweredState,
  getAskUserAnsweredStateLabel,
  getVibeTeammateRunIdFromJsonContent,
  normalizeAskUserQuestions,
} from '@/lib/askUserQuestion';
import {
  getNextProjectChatAutoScroll,
  isProjectChatNearBottom,
} from '@/lib/projectChatScroll';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { Prism as SyntaxHighlighter } from 'react-syntax-highlighter';
import { getClaudeSyntaxTheme } from '@/lib/claudeSyntaxTheme';
import { useTheme } from '@/hooks';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';

/** 用于列表展示的消息，可带前端仅有的「发送中」「发送失败」状态 */
type DisplayMessage = Message & { _sending?: boolean; _error?: string };

/** 展示时把 @[project_agent_id]displayName 换成 @displayName，只显示人名 */
function displayMentionContent(content: string): string {
  return content.replace(/@\[[^\]]+\]([^\s@]*)/g, '@$1');
}


// ── Claude Content Blocks 渲染组件 ───────────────────────────────────────────

interface ToolUseCardProps {
  tool: ClaudeToolUseBlock;
  onExecute?: (toolId: string, name: string, input: Record<string, unknown>) => void;
  onReject?: (toolId: string) => void;
  status?: 'pending' | 'executing' | 'completed' | 'rejected';
}

/** 项目聊天：等价于 Agent SDK `canUseTool` 里对 AskUserQuestion 返回 `updatedInput: { questions, answers }`；此处通过 stdin 发送 tool_result JSON。 */
const MAIN_TEAMMATE_RUNNING: Member['status'] = 'running';

/** 主 teammate 未在跑时先启动，便于 stdin 提交 AskUserQuestion（子任务进程 `task:…` 不在此启动） */
async function ensureMainTeammateRunningForAskUser(params: {
  projectId: string;
  projectAgentId: string;
  agentId: string;
  projectPath: string;
  submitSessionId: string;
  memberStatus?: Member['status'];
}): Promise<void> {
  if (params.submitSessionId.startsWith('task:')) return;
  if (params.memberStatus === MAIN_TEAMMATE_RUNNING) return;
  try {
    await api.startTeammateAgent(
      params.projectAgentId,
      params.agentId,
      params.projectPath,
      params.projectId,
    );
    await new Promise((r) => setTimeout(r, 450));
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    if (msg.includes('already in use') || msg.includes('已在')) {
      return;
    }
    throw e;
  }
}

const AskUserQuestionBlock: React.FC<{
  projectId: string;
  tool: ClaudeToolUseBlock;
  /** 发往 `submit_teammate_tool_result` 的 registry 键：主进程为 `project_agent_id`，子进程为 `json_content._vibe_teammate_run_id` */
  submitSessionId: string;
  /** 该成员在项目中的 `project_agents.id`，用于在未 running 时启动主进程 */
  projectAgentId: string;
  agentId: string;
  projectPath: string;
  memberStatus?: Member['status'];
  onAnswered: (toolUseId: string, receiptMessage?: Message | null) => void;
}> = ({
  projectId,
  tool,
  submitSessionId,
  projectAgentId,
  agentId,
  projectPath,
  memberStatus,
  onAnswered,
}) => {
  const [submitting, setSubmitting] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const questions = normalizeAskUserQuestions(tool.input?.questions);
  const [selections, setSelections] = useState<Record<number, string | string[]>>({});

  const setSingle = (qIdx: number, label: string) => {
    setSelections((prev) => ({ ...prev, [qIdx]: label }));
  };

  const toggleMulti = (qIdx: number, label: string, checked: boolean) => {
    setSelections((prev) => {
      const cur = prev[qIdx];
      const arr = Array.isArray(cur) ? [...cur] : cur ? [cur as string] : [];
      if (checked) {
        if (!arr.includes(label)) arr.push(label);
      } else {
        const i = arr.indexOf(label);
        if (i >= 0) arr.splice(i, 1);
      }
      return { ...prev, [qIdx]: arr };
    });
  };

  const submit = async () => {
    setErr(null);
    const built = buildAskUserQuestionPayload(questions, selections);
    if (!built.ok) {
      setErr(built.error);
      return;
    }
    const payload = built.payload;
    setSubmitting(true);
    try {
      await ensureMainTeammateRunningForAskUser({
        projectId,
        projectAgentId,
        agentId,
        projectPath,
        submitSessionId,
        memberStatus,
      });
      const receiptMessage = await api.submitTeammateToolResult(
        projectId,
        submitSessionId,
        tool.id,
        payload,
        false,
      );
      onAnswered(tool.id, receiptMessage);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  };

  if (questions.length === 0) {
    return (
      <ToolUseCard tool={tool} />
    );
  }

  return (
    <div className="rounded-lg border border-violet-200 bg-violet-50/80 px-3 py-3 space-y-4 text-left">
      <div className="flex items-center gap-2 text-sm font-medium text-violet-900">
        <span aria-hidden>❓</span>
        <span>需要你的选择</span>
      </div>
      {questions.map((q, qIdx) => (
        <div key={qIdx} className="space-y-2">
          {q.header && (
            <div className="text-xs font-semibold text-violet-800 uppercase tracking-wide">{q.header}</div>
          )}
          <p className="text-sm text-gray-800">{q.question}</p>
          {q.multiSelect ? (
            <div className="space-y-2 pl-0.5">
              {q.options.map((opt) => {
                const arr = Array.isArray(selections[qIdx]) ? (selections[qIdx] as string[]) : [];
                const checked = arr.includes(opt.label);
                return (
                  <div key={opt.label} className="flex items-start gap-2">
                    <input
                      type="checkbox"
                      id={`${tool.id}-q${qIdx}-${opt.label}`}
                      className="mt-1 h-4 w-4 rounded border-gray-300"
                      checked={checked}
                      onChange={(e: React.ChangeEvent<HTMLInputElement>) =>
                        toggleMulti(qIdx, opt.label, e.target.checked)
                      }
                    />
                    <Label htmlFor={`${tool.id}-q${qIdx}-${opt.label}`} className="text-sm font-normal cursor-pointer leading-snug">
                      <span className="font-medium text-gray-900">{opt.label}</span>
                      {opt.description && (
                        <span className="block text-xs text-gray-500 mt-0.5">{opt.description}</span>
                      )}
                    </Label>
                  </div>
                );
              })}
            </div>
          ) : (
            <RadioGroup
              value={(selections[qIdx] as string) || ''}
              onValueChange={(v) => setSingle(qIdx, v)}
              className="space-y-2"
            >
              {q.options.map((opt) => (
                <div key={opt.label} className="flex items-start gap-2">
                  <RadioGroupItem value={opt.label} id={`${tool.id}-q${qIdx}-${opt.label}`} className="mt-1" />
                  <Label htmlFor={`${tool.id}-q${qIdx}-${opt.label}`} className="text-sm font-normal cursor-pointer leading-snug">
                    <span className="font-medium text-gray-900">{opt.label}</span>
                    {opt.description && (
                      <span className="block text-xs text-gray-500 mt-0.5">{opt.description}</span>
                    )}
                  </Label>
                </div>
              ))}
            </RadioGroup>
          )}
        </div>
      ))}
      {err && (
        <p className="text-xs text-red-600">{err}</p>
      )}
      <Button
        type="button"
        size="sm"
        className="w-full sm:w-auto bg-violet-600 hover:bg-violet-700"
        disabled={submitting}
        onClick={() => void submit()}
      >
        {submitting ? (
          <>
            <Loader2 className="w-3.5 h-3.5 mr-1 animate-spin inline" />
            提交中…
          </>
        ) : (
          '提交答案'
        )}
      </Button>
    </div>
  );
};

const ToolUseCard: React.FC<ToolUseCardProps> = ({ tool, status = 'pending' }) => {
  const toolIcon = {
    bash: '💻',
    read_file: '📄',
    read_multiple_files: '📁',
    write: '✍️',
    create: '🆕',
    edit: '✏️',
    search_files: '🔍',
    glob: '🌐',
    web_fetch: '🌐',
    web_search: '🔎',
    github: '🐙',
    terminal: '💻',
  }[tool.name] || '🔧';

  const isExecuting = status === 'executing';

  return (
    <div className="bg-blue-50 border border-blue-200 rounded-lg p-3 my-2">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <span className="text-lg">{toolIcon}</span>
          <span className="font-mono text-sm font-medium text-blue-700">{tool.name}</span>
          <Badge variant="outline" className="text-xs">
            {status === 'pending' && '待执行'}
            {status === 'executing' && '执行中'}
            {status === 'completed' && '已完成'}
            {status === 'rejected' && '已拒绝'}
          </Badge>
        </div>
        {isExecuting && (
          <Loader2 className="w-4 h-4 animate-spin text-blue-500" />
        )}
      </div>
      <pre className="mt-2 text-xs bg-white p-2 rounded overflow-x-auto border border-blue-100">
        {JSON.stringify(tool.input, null, 2)}
      </pre>
    </div>
  );
};

/** 用于在项目聊天中把 AskUserQuestion 渲染为可点击表单 */
interface AskUserQuestionHandlerProps {
  projectId: string;
  projectAgentId: string;
  /** 提交 tool_result 时发往的 registry run_id（缺省则等于 projectAgentId） */
  submitSessionId: string;
  agentId: string;
  projectPath: string;
  senderId: string;
  questionCreatedAt: string;
  memberStatus?: Member['status'];
  messages: Pick<Message, 'sender_id' | 'created_at' | 'message_type'>[];
  answeredToolUseIds: Record<string, boolean>;
  onToolAnswered: (toolUseId: string, receiptMessage?: Message | null) => void;
}

// 渲染单个 content block
interface ContentBlockRendererProps {
  block: ClaudeContentBlock;
  askUserHandler?: AskUserQuestionHandlerProps;
}

const ContentBlockRenderer: React.FC<ContentBlockRendererProps> = ({ block, askUserHandler }) => {
  const syntaxTheme = getClaudeSyntaxTheme(useTheme().theme);

  switch (block.type) {
    case 'text':
      return block.text ? (
        <ReactMarkdown
          remarkPlugins={[remarkGfm]}
          components={{
            p: ({ children, ...props }) => <span {...props}>{children}</span>,
            code({ node, inline, className, children, ...props }: any) {
              const match = /language-(\w+)/.exec(className || '');
              return !inline && match ? (
                <SyntaxHighlighter
                  style={syntaxTheme}
                  language={match[1]}
                  PreTag="div"
                  customStyle={{ margin: 0 }}
                  {...props}
                >
                  {String(children).replace(/\n$/, '')}
                </SyntaxHighlighter>
              ) : (
                <code className={className} {...props}>
                  {children}
                </code>
              );
            },
          }}
        >
          {block.text}
        </ReactMarkdown>
      ) : null;

    case 'tool_use': {
      const tu = block as ClaudeToolUseBlock;
      const answeredKey =
        askUserHandler ? buildAskUserAnswerKey(askUserHandler.projectAgentId, tu.id) : '';
      const answeredState = askUserHandler
        ? describeAskUserAnsweredState({
            sessionId: askUserHandler.projectAgentId,
            toolUseId: tu.id,
            senderId: askUserHandler.senderId,
            questionCreatedAt: askUserHandler.questionCreatedAt,
            answeredToolUseIds: askUserHandler.answeredToolUseIds,
            messages: askUserHandler.messages,
            memberStatus: askUserHandler.memberStatus,
          })
        : 'unanswered';
      if (
        tu.name === 'AskUserQuestion' &&
        askUserHandler &&
        answeredState === 'unanswered'
      ) {
        return (
          <AskUserQuestionBlock
            projectId={askUserHandler.projectId}
            tool={tu}
            submitSessionId={askUserHandler.submitSessionId}
            projectAgentId={askUserHandler.projectAgentId}
            agentId={askUserHandler.agentId}
            projectPath={askUserHandler.projectPath}
            memberStatus={askUserHandler.memberStatus}
            onAnswered={askUserHandler.onToolAnswered}
          />
        );
      }
      if (
        tu.name === 'AskUserQuestion' &&
        askUserHandler?.answeredToolUseIds[answeredKey] &&
        answeredState !== 'unanswered'
      ) {
        const toneClass =
          answeredState === 'error'
            ? 'border-red-200 bg-red-50/90 text-red-800'
            : answeredState === 'completed'
              ? 'border-blue-200 bg-blue-50/90 text-blue-800'
              : answeredState === 'stopped'
                ? 'border-slate-200 bg-slate-50/90 text-slate-700'
                : 'border-emerald-200 bg-emerald-50/90 text-emerald-800';
        return (
          <div className={cn('rounded-lg border px-3 py-2 text-xs', toneClass)}>
            {getAskUserAnsweredStateLabel(answeredState)}
          </div>
        );
      }
      return <ToolUseCard tool={tu} />;
    }

    case 'thinking':
      return block.thinking ? (
        <ThinkingWidget thinking={displayMentionContent(block.thinking)} />
      ) : null;

    case 'tool_result':
      return (
        <div className={cn(
          'rounded p-2 my-1 text-xs font-mono',
          block.is_error ? 'bg-red-50 border border-red-200 text-red-700' : 'bg-gray-50 border border-gray-200'
        )}>
          {block.is_error && (
            <div className="flex items-center gap-1 text-red-600 mb-1">
              <AlertCircle className="w-3 h-3" />
              <span>Error</span>
            </div>
          )}
          <pre className="whitespace-pre-wrap">{block.content}</pre>
        </div>
      );

    case 'image_url':
      return block.image_url?.url ? (
        <img
          src={block.image_url.url}
          alt="User provided image"
          className="max-w-full rounded-lg border border-gray-200"
        />
      ) : null;

    default:
      return null;
  }
};

// 渲染完整的 content blocks 数组
interface ClaudeContentRendererProps {
  jsonContent?: string;
  fallbackContent?: string;
  askUserHandler?: AskUserQuestionHandlerProps;
}

const ClaudeContentRenderer: React.FC<ClaudeContentRendererProps> = ({
  jsonContent,
  fallbackContent,
  askUserHandler,
}) => {
  const blocks = parseClaudeContent(jsonContent);

  // 如果没有 blocks 或只有纯文本，回退到原来的渲染方式
  if (blocks.length === 0 || (blocks.length === 1 && blocks[0].type === 'text' && !blocks[0].text)) {
    return fallbackContent ? (
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          p: ({ children, ...props }) => <span {...props}>{children}</span>,
        }}
      >
        {displayMentionContent(fallbackContent)}
      </ReactMarkdown>
    ) : null;
  }

  // 如果只有一个文本 block，使用原来的 Markdown 渲染
  if (blocks.length === 1 && blocks[0].type === 'text') {
    return (
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          p: ({ children, ...props }) => <span {...props}>{children}</span>,
          code({ node, inline, className, children, ...props }: any) {
            const syntaxTheme = getClaudeSyntaxTheme(useTheme().theme);
            const match = /language-(\w+)/.exec(className || '');
            return !inline && match ? (
              <SyntaxHighlighter
                style={syntaxTheme}
                language={match[1]}
                PreTag="div"
                customStyle={{ margin: 0 }}
                {...props}
              >
                {String(children).replace(/\n$/, '')}
              </SyntaxHighlighter>
            ) : (
              <code className={className} {...props}>
                {children}
              </code>
            );
          },
        }}
      >
        {displayMentionContent(blocks[0].text)}
      </ReactMarkdown>
    );
  }

  // 多个 blocks 或包含非文本内容，渲染每个 block
  return (
    <div className="space-y-1">
      {blocks.map((block, index) => (
        <ContentBlockRenderer
          key={block.type === 'tool_use' ? (block as ClaudeToolUseBlock).id : index}
          block={block}
          askUserHandler={askUserHandler}
        />
      ))}
    </div>
  );
};

// ── 共享类型（ThreeLevelLayout 会从此处导入） ──────────────────────────────

export interface ProjectInfo {
  project_id: string;
  project_name: string;
  workspace_id: string;
  workspace_path: string;
  initializing?: boolean;
  preset_id?: string | null;
  /** 与 DB `gsdt_enabled` 一致；未列出时视为 false */
  gsdt_enabled?: boolean;
  /** 后台创建群成员失败时的错误文案 */
  init_error?: string | null;
  progress?: { step: string; message: string } | null;
}

export interface Member {
  id: string;
  projectAgentId?: string;
  name: string;
  avatar?: string;
  /** 成员/Agent 的主题色，用作头像背景，不参与首字母计算 */
  color?: string;
  role_type?: string;
  status?: 'pending' | 'running' | 'completed' | 'stopped' | 'error';
  /** 该成员在此项目中使用的 Git 仓库地址 */
  git_repo?: string;
  /** 该成员在此项目中使用的 Git 分支 */
  git_branch?: string;
  /** 该成员专属工作目录（配置了 git_repo 时自动 clone 到此路径） */
  work_dir?: string;
}

// ── Props ───────────────────────────────────────────────────────────────────

interface ProjectChatViewProps {
  projectId: string;
  projectName: string;
  projectMembers: Member[];
  selectedProject: ProjectInfo;
}

// ── Component ───────────────────────────────────────────────────────────────

export const ProjectChatView: React.FC<ProjectChatViewProps> = ({
  projectId,
  projectMembers,
  selectedProject,
}) => {
  const PAGE_SIZE = 20;
  const { theme } = useTheme();
  const syntaxTheme = getClaudeSyntaxTheme(theme);

  // ── 消息状态 ──────────────────────────────────────────────────────────────
  const [messages, setMessages] = useState<DisplayMessage[]>([]);
  const [loadingMessages, setLoadingMessages] = useState(false);
  const [isSending, setIsSending] = useState(false);

  // ── 分页游标 ──────────────────────────────────────────────────────────────
  const [hasMoreMessages, setHasMoreMessages] = useState(false);
  const [isLoadingOlderMessages, setIsLoadingOlderMessages] = useState(false);

  // ref 版本，供 scroll handler 读取（避免 stale closure）
  const hasMoreMessagesRef = useRef(false);
  const oldestCreatedAtRef = useRef<string | null>(null);
  const isLoadingOlderRef = useRef(false);

  // ── 滚动 refs ─────────────────────────────────────────────────────────────
  const messagesContainerRef = useRef<HTMLDivElement>(null);
  const messagesBottomRef = useRef<HTMLDivElement>(null);
  const shouldAutoScrollRef = useRef(true);
  const isProgrammaticScrollRef = useRef(false);
  const scrollRestorationRef = useRef<{ scrollTop: number; scrollHeight: number } | null>(null);
  const isPrependingRef = useRef(false);

  // ── 角色标签映射 ────────────────────────────────────────────────────────────
  const ROLE_LABELS: Record<string, string> = {
    review_lead: '组长',
    business_analyst: '产品规划师',
    product_planner: '产品规划师',
    tech_architect: '技术架构师',
    ux_expert: '用户体验专家',
    market_researcher: '需求分析师',
    requirements_analyst: '需求分析师',
    risk_analyst: '风险分析师',
    devils_advocate: '魔鬼代言人',
    market_analyst: '市场分析师',
    business_strategist: '商业策略师',
    competitor_analyst: '竞品分析师',
    user_researcher: '用户研究员',
    investment_analyst: '投资分析师',
    financial_analyst: '财务分析师',
    tech_advisor: '技术顾问',
    teamlead: 'Team Lead',
    pm: 'PM',
    backend: '后端',
    frontend: '前端',
    desktop: '桌面端',
    mobile: '移动端',
    qa: 'QA',
    uiux: 'UI/UX',
  };

  const memberRoleMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of projectMembers) {
      if (m.id && m.role_type) {
        map.set(m.id, ROLE_LABELS[m.role_type] ?? m.role_type);
      }
    }
    return map;
  }, [projectMembers]);

  const memberColorMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of projectMembers) {
      if (m.id && m.color) {
        map.set(m.id, m.color);
      }
    }
    return map;
  }, [projectMembers]);

  // ── Token 统计（仅 preset 项目） ───────────────────────────────────────────
  const [tokenUsage, setTokenUsage] = useState<PresetProjectTokenUsage | null>(null);
  const [showTokenPanel, setShowTokenPanel] = useState(false);
  const isPresetProject = !!selectedProject.preset_id;

  const refreshTokenUsage = async () => {
    if (!isPresetProject) return;
    try {
      const usage = await api.getPresetProjectTokenUsage(projectId);
      setTokenUsage(usage);
    } catch (err) {
      console.error('[ProjectChatView] Failed to fetch token usage:', err);
    }
  };

  // ── 拖拽分隔条 ────────────────────────────────────────────────────────────
  const [dividerPosition, setDividerPosition] = useState(70);
  const [isDragging, setIsDragging] = useState(false);

  /** 已提交的 AskUserQuestion 记录：`session_id::tool_use_id`，避免重开后重复提交 */
  const [answeredAskToolUseIds, setAnsweredAskToolUseIds] = useState<Record<string, boolean>>({});

  const preserveCurrentAutoScroll = () => {
    shouldAutoScrollRef.current = getNextProjectChatAutoScroll({
      previousShouldAutoScroll: shouldAutoScrollRef.current,
      reason: 'message-appended',
    });
  };

  const enableAutoScrollForUserAction = () => {
    shouldAutoScrollRef.current = getNextProjectChatAutoScroll({
      previousShouldAutoScroll: shouldAutoScrollRef.current,
      reason: 'user-initiated-append',
    });
  };

  // 从内容中解析第一个 @ 提及的展示名：@[project_agent_id]displayName → displayName，@name → name
  const parseTargetNameFromContent = (content: string): string | undefined => {
    const bracketed = content.trim().match(/@\[[^\]]+\]([^\s@]*)/);
    if (bracketed?.[1]) return bracketed[1];
    const plain = content.trim().match(/@(\S+)/);
    return plain ? plain[1] : undefined;
  };

  // ── 发送消息（乐观更新：先显示「发送中」，成功后再替换为后端返回的消息；失败时保留消息并标为失败）──
  const handleSendMessage = async (text: string, _model: 'sonnet' | 'opus') => {
    if (!text.trim()) return;
    const optimisticId = `opt-${Date.now()}`;
    const targetNameFromContent = parseTargetNameFromContent(text);
    const optimisticMsg: DisplayMessage = {
      id: optimisticId,
      project_id: projectId,
      sender_id: 'user',
      sender_name: 'You',
      target_id: '',
      target_name: targetNameFromContent,
      content: text.trim(),
      message_type: 'user',
      created_at: new Date().toISOString(),
      _sending: true,
    };
    setMessages(prev => [...prev, optimisticMsg]);
    enableAutoScrollForUserAction();
    setIsSending(true);
    try {
      const sentMessage = await api.sendMessage(projectId, text.trim());
      setMessages(prev =>
        prev.map(m => (m.id === optimisticId ? { ...sentMessage } : m))
      );
    } catch (error) {
      console.error('Failed to send message:', error);
      const errMsg = error instanceof Error ? error.message : String(error);
      setMessages(prev =>
        prev.map(m =>
          m.id === optimisticId
            ? { ...m, _sending: false, _error: errMsg }
            : m
        )
      );
    } finally {
      setIsSending(false);
    }
  };

  // ── 加载更早历史消息 ──────────────────────────────────────────────────────
  const loadOlderMessages = async () => {
    if (
      isLoadingOlderRef.current ||
      !hasMoreMessagesRef.current ||
      !oldestCreatedAtRef.current
    ) return;

    const el = messagesContainerRef.current;
    if (!el) return;

    isLoadingOlderRef.current = true;
    setIsLoadingOlderMessages(true);

    scrollRestorationRef.current = { scrollTop: el.scrollTop, scrollHeight: el.scrollHeight };
    isPrependingRef.current = true;

    try {
      const result = await api.getMessages(projectId, PAGE_SIZE, oldestCreatedAtRef.current);
      setMessages(prev => [...result.messages, ...prev]);
      hasMoreMessagesRef.current = result.has_more;
      oldestCreatedAtRef.current = result.oldest_created_at;
      setHasMoreMessages(result.has_more);
    } catch (err) {
      console.error('[ProjectChatView] Failed to load older messages:', err);
      isPrependingRef.current = false;
    } finally {
      setTimeout(() => {
        isLoadingOlderRef.current = false;
        setIsLoadingOlderMessages(false);
      }, 300);
    }
  };

  // ── 滚动事件处理 ──────────────────────────────────────────────────────────
  const handleMessagesScroll = () => {
    if (isProgrammaticScrollRef.current) return;
    const el = messagesContainerRef.current;
    if (!el) return;

    shouldAutoScrollRef.current = isProjectChatNearBottom({
      scrollTop: el.scrollTop,
      scrollHeight: el.scrollHeight,
      clientHeight: el.clientHeight,
    });

    if (el.scrollTop < 150 && hasMoreMessagesRef.current) {
      loadOlderMessages();
    }
  };

  // ── 拖拽分隔条 ────────────────────────────────────────────────────────────
  const handleDividerMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    setIsDragging(true);
  };

  useEffect(() => {
    const handleMouseMove = (e: MouseEvent) => {
      if (!isDragging) return;
      const container = document.getElementById('main-content-container');
      if (!container) return;
      const rect = container.getBoundingClientRect();
      const newPosition = ((e.clientY - rect.top) / rect.height) * 100;
      if (newPosition >= 20 && newPosition <= 80) {
        setDividerPosition(newPosition);
      }
    };
    const handleMouseUp = () => setIsDragging(false);

    if (isDragging) {
      document.addEventListener('mousemove', handleMouseMove);
      document.addEventListener('mouseup', handleMouseUp);
    }
    return () => {
      document.removeEventListener('mousemove', handleMouseMove);
      document.removeEventListener('mouseup', handleMouseUp);
    };
  }, [isDragging]);

  // ── 初始加载消息 + 监听新消息 ─────────────────────────────────────────────
  useEffect(() => {
    const fetchMessages = async () => {
      try {
        setLoadingMessages(true);
        setAnsweredAskToolUseIds({});
        hasMoreMessagesRef.current = false;
        oldestCreatedAtRef.current = null;
        shouldAutoScrollRef.current = getNextProjectChatAutoScroll({
          previousShouldAutoScroll: shouldAutoScrollRef.current,
          reason: 'initial-load',
        });

        const [result, answeredToolUses] = await Promise.all([
          api.getMessages(projectId, PAGE_SIZE),
          api.getAnsweredToolUses(projectId),
        ]);
        setMessages(result.messages);
        setAnsweredAskToolUseIds(buildAnsweredToolUseMap(answeredToolUses));
        hasMoreMessagesRef.current = result.has_more;
        oldestCreatedAtRef.current = result.oldest_created_at;
        setHasMoreMessages(result.has_more);
      } catch (error) {
        console.error('Failed to fetch messages:', error);
        setMessages([]);
        setAnsweredAskToolUseIds({});
      } finally {
        setLoadingMessages(false);
      }
    };

    fetchMessages();
    refreshTokenUsage();

    let unlisten: (() => void) | undefined;
    const setupListener = async () => {
      unlisten = await listen<Message>(`new-message:${projectId}`, (event) => {
        setMessages(prev =>
          prev.some((m) => m.id === event.payload.id) ? prev : [...prev, event.payload]
        );
        preserveCurrentAutoScroll();
        // Refresh token stats when new response/synthesis arrives
        if (['response', 'synthesis'].includes(event.payload.message_type)) {
          refreshTokenUsage();
        }
      });
    };
    setupListener();

    return () => {
      if (unlisten) unlisten();
    };
  }, [projectId]);

  // ── 新消息自动滚动到底部 ──────────────────────────────────────────────────
  useEffect(() => {
    if (messages.length === 0 || !shouldAutoScrollRef.current) return;
    requestAnimationFrame(() => {
      const el = messagesContainerRef.current;
      if (!el) return;
      isProgrammaticScrollRef.current = true;
      el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
      setTimeout(() => { isProgrammaticScrollRef.current = false; }, 400);
    });
  }, [messages.length]);

  // ── 向前追加历史消息后恢复滚动位置 ───────────────────────────────────────
  useEffect(() => {
    if (!isPrependingRef.current || !scrollRestorationRef.current) return;
    isPrependingRef.current = false;
    const restoration = scrollRestorationRef.current;
    scrollRestorationRef.current = null;

    requestAnimationFrame(() => {
      const el = messagesContainerRef.current;
      if (el) {
        el.scrollTop = restoration.scrollTop + (el.scrollHeight - restoration.scrollHeight);
      }
    });
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [messages.length]);

  // ── 重置 hasMore 状态（切换项目时） ─────────────────────────────────────────
  useEffect(() => {
    setHasMoreMessages(false);
  }, [projectId]);

  useEffect(() => {
    setAnsweredAskToolUseIds({});
  }, [projectId]);

  // ── 格式化 token 数量 ────────────────────────────────────────────────────
  const formatTokens = (n: number): string => {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
    if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
    return String(n);
  };
  const formatCost = (n: number): string => {
    if (n === 0) return '$0';
    if (n < 0.01) return `$${n.toFixed(4)}`;
    return `$${n.toFixed(2)}`;
  };

  // ── 渲染 ─────────────────────────────────────────────────────────────────

  return (
    <div
      className="flex-1 flex flex-col overflow-hidden"
      id="main-content-container"
    >
      {/* Token 统计条（仅 preset 项目且有数据时显示） */}
      {isPresetProject && tokenUsage && tokenUsage.total_tokens > 0 && (
        <div className="flex-shrink-0 border-b border-gray-200 bg-gradient-to-r from-amber-50 to-orange-50">
          {/* 汇总条 */}
          <button
            onClick={() => setShowTokenPanel(!showTokenPanel)}
            className="w-full flex items-center justify-between px-4 py-2 hover:bg-amber-100/40 transition-colors"
          >
            <div className="flex items-center gap-3 text-sm">
              <Coins className="w-4 h-4 text-amber-600" />
              <span className="font-medium text-gray-700">Token 消耗</span>
              <span className="text-gray-500">
                <ArrowDownUp className="w-3 h-3 inline mr-0.5 text-gray-400" />
                {formatTokens(tokenUsage.total_input_tokens)} in / {formatTokens(tokenUsage.total_output_tokens)} out
              </span>
              <span className="text-amber-700 font-medium">{formatCost(tokenUsage.total_cost_usd)}</span>
              <span className="text-gray-400 text-xs">({tokenUsage.total_messages} 次调用)</span>
            </div>
            {showTokenPanel ? (
              <ChevronUp className="w-4 h-4 text-gray-400" />
            ) : (
              <ChevronDown className="w-4 h-4 text-gray-400" />
            )}
          </button>

          {/* 展开后的详细面板 */}
          {showTokenPanel && (
            <div className="px-4 pb-3 pt-1">
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2">
                {tokenUsage.by_role.map((role) => {
                  const roleLabel = ROLE_LABELS[role.role_type] ?? role.role_type;
                  const pct = tokenUsage.total_tokens > 0
                    ? ((role.total_tokens / tokenUsage.total_tokens) * 100).toFixed(0)
                    : '0';
                  return (
                    <div
                      key={role.sender_id}
                      className="rounded-lg border border-amber-200/60 bg-white/70 px-3 py-2 text-xs"
                    >
                      <div className="flex items-center justify-between mb-1">
                        <span className="font-medium text-gray-700 truncate" title={role.sender_name}>
                          {role.sender_name}
                        </span>
                        <span className="text-amber-600 font-semibold ml-1">{formatCost(role.cost_usd)}</span>
                      </div>
                      <div className="text-gray-400">
                        <span className="text-amber-500/80">{roleLabel}</span>
                        {' · '}
                        {formatTokens(role.input_tokens)} in / {formatTokens(role.output_tokens)} out
                        {' · '}
                        <span className="text-gray-500">{pct}%</span>
                      </div>
                      {/* 占比进度条 */}
                      <div className="mt-1.5 h-1 rounded-full bg-amber-100 overflow-hidden">
                        <div
                          className="h-full rounded-full bg-amber-400"
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}

      {/* 上部分：消息列表 */}
      <div
        className="overflow-hidden flex flex-col"
        style={{ height: `${dividerPosition}%` }}
      >
        {loadingMessages ? (
          <div className="flex-1 flex items-center justify-center">
            <Loader2 className="w-6 h-6 animate-spin text-blue-500" />
          </div>
        ) : messages.length === 0 ? (
          <div className="flex-1 flex items-center justify-center text-gray-300">
            <div className="text-center">
              <MessageSquare className="w-16 h-16 mx-auto mb-4 opacity-50" />
              <p className="text-lg">暂无消息</p>
              <p className="text-sm mt-2">发送消息开始对话</p>
            </div>
          </div>
        ) : (
          <ScrollArea
            ref={messagesContainerRef}
            className="flex-1 p-4"
            onScroll={handleMessagesScroll}
          >
            {/* 顶部：加载更早历史的指示器 */}
            {hasMoreMessages && (
              <div className="flex items-center justify-center py-2 mb-2">
                {isLoadingOlderMessages ? (
                  <div className="flex items-center gap-2 text-xs text-gray-400">
                    <div className="w-3 h-3 border-2 border-gray-400 border-t-transparent rounded-full animate-spin" />
                    <span>加载历史消息...</span>
                  </div>
                ) : (
                  <span className="text-xs text-gray-300 select-none">↑ 继续向上滚动加载更多</span>
                )}
              </div>
            )}

            <div className="space-y-4">
              {messages.map((msg) => {
                // ── 系统通知消息：居中分隔线样式 ──
                if (msg.message_type === 'system_notification') {
                  return (
                    <div key={msg.id} className="flex items-center gap-3 my-2 select-none">
                      <div className="flex-1 h-px bg-gray-200" />
                      <span className="text-xs text-gray-400 whitespace-nowrap px-2">
                        {msg.content}
                      </span>
                      <div className="flex-1 h-px bg-gray-200" />
                    </div>
                  );
                }

                const isAgentToAgent = msg.sender_id !== 'user' && msg.target_id !== 'user';

                const senderLabel = msg.sender_id === 'user'
                  ? `You → @${msg.target_name || 'All'}`
                  : isAgentToAgent
                    ? `${msg.sender_name} → @${msg.target_name}`
                    : `${msg.sender_name} → You`;

                return (
                  <div
                    key={msg.id}
                    className={cn(
                      'flex gap-3',
                      msg.sender_id === 'user' ? 'flex-row-reverse' : 'flex-row',
                    )}
                  >
                    {/* 头像 */}
                    <Avatar
                      avatar={msg.sender_avatar}
                      name={msg.sender_name ?? ''}
                      variant={msg.sender_id === 'user' ? 'user' : isAgentToAgent ? 'agent-to-agent' : 'agent'}
                      backgroundColor={msg.sender_color}
                    />

                    {/* 消息内容 */}
                    <div className={cn(
                      'flex flex-col max-w-[70%]',
                      msg.sender_id === 'user' ? 'items-end' : 'items-start',
                    )}>
                      <div className="flex items-center gap-2 mb-1">
                        {msg.message_type === 'synthesis' && (
                          <span className="text-xs font-semibold text-emerald-600 bg-emerald-50 px-1.5 py-0.5 rounded border border-emerald-200">
                            综合结论
                          </span>
                        )}
                        {isAgentToAgent && msg.message_type !== 'synthesis' && (() => {
                          const agentColor = msg.sender_color || memberColorMap.get(msg.sender_id);
                          return (
                            <span
                              className="text-xs font-semibold px-1.5 py-0.5 rounded"
                              style={agentColor ? {
                                color: agentColor,
                                backgroundColor: `${agentColor}15`,
                              } : {
                                color: '#a855f7',
                                backgroundColor: '#faf5ff',
                              }}
                            >
                              {memberRoleMap.get(msg.sender_id) ?? 'Agent'}
                            </span>
                          );
                        })()}
                        {(() => {
                          const labelColor = isAgentToAgent
                            ? (msg.sender_color || memberColorMap.get(msg.sender_id) || undefined)
                            : undefined;
                          return (
                            <span
                              className={cn('text-xs font-medium', !labelColor && (isAgentToAgent ? 'text-purple-600' : 'text-gray-600'))}
                              style={labelColor ? { color: labelColor } : undefined}
                            >
                              {senderLabel}
                            </span>
                          );
                        })()}
                        <span className="text-xs text-gray-400">
                          {new Date(msg.created_at).toLocaleTimeString()}
                        </span>
                        {(msg as DisplayMessage)._sending && (
                          <span className="text-xs text-amber-500 flex items-center gap-1">
                            <Loader2 className="w-3 h-3 animate-spin" />
                            发送中
                          </span>
                        )}
                        {(msg as DisplayMessage)._error && (
                          <span className="text-xs text-red-500" title={(msg as DisplayMessage)._error}>
                            发送失败
                          </span>
                        )}
                      </div>
                      {/*消息气泡*/}
                      {(() => {
                        const bubbleColor = isAgentToAgent
                          ? (msg.sender_color || memberColorMap.get(msg.sender_id))
                          : undefined;
                        const bubbleStyle = (bubbleColor && msg.message_type !== 'synthesis' && msg.message_type !== 'thinking')
                          ? { backgroundColor: `${bubbleColor}0A`, borderColor: `${bubbleColor}30` }
                          : undefined;
                        const projectAgentIdForAsk =
                          msg.sender_id !== 'user'
                            ? projectMembers.find((m) => m.id === msg.sender_id)?.projectAgentId
                            : undefined;
                        const memberForAsk =
                          msg.sender_id !== 'user'
                            ? projectMembers.find((m) => m.id === msg.sender_id)
                            : undefined;
                        const vibeRunId = getVibeTeammateRunIdFromJsonContent(msg.json_content);
                        const askUserHandlerForMsg: AskUserQuestionHandlerProps | undefined =
                          projectAgentIdForAsk && memberForAsk?.id
                            ? {
                                projectId,
                                projectAgentId: projectAgentIdForAsk,
                                submitSessionId: vibeRunId ?? projectAgentIdForAsk,
                                agentId: memberForAsk.id,
                                projectPath: selectedProject.workspace_path,
                                senderId: msg.sender_id,
                                questionCreatedAt: msg.created_at,
                                memberStatus: memberForAsk?.status,
                                messages,
                                answeredToolUseIds: answeredAskToolUseIds,
                                onToolAnswered: (toolUseId: string, receiptMessage?: Message | null) => {
                                  const answeredKey = buildAskUserAnswerKey(projectAgentIdForAsk, toolUseId);
                                  setAnsweredAskToolUseIds((prev) => ({ ...prev, [answeredKey]: true }));
                                  if (receiptMessage) {
                                    setMessages((prev) =>
                                      prev.some((existing) => existing.id === receiptMessage.id)
                                        ? prev
                                        : [...prev, receiptMessage]
                                    );
                                    enableAutoScrollForUserAction();
                                  }
                                },
                              }
                            : undefined;
                        return (
                      <div
                        className={cn(
                          'rounded-lg px-4 py-2 w-full',
                          msg.sender_id === 'user'
                            ? 'bg-blue-500 text-white'
                            : msg.message_type === 'synthesis'
                              ? 'bg-emerald-50 text-emerald-900 border border-emerald-200'
                              : isAgentToAgent
                                ? (bubbleStyle ? 'text-gray-800 border' : 'bg-purple-50 text-purple-900 border border-purple-200')
                                : msg.message_type === 'thinking'
                                  ? 'bg-yellow-100 text-yellow-800'
                                  : 'bg-gray-100 text-gray-800',
                        )}
                        style={bubbleStyle}
                      >
                        {msg.message_type === 'thinking' ? (
                          <ThinkingWidget thinking={displayMentionContent(msg.content ?? '')} />
                        ) : (
                          // 如果有有效的 json_content，使用新的渲染器解析结构化内容
                          msg.json_content && msg.json_content.trim() ? (
                            <div
                              className={cn(
                                'text-sm break-words prose prose-sm max-w-none',
                                msg.sender_id === 'user'
                                  ? 'prose-invert prose-p:my-1 prose-ul:my-1 prose-ol:my-1 [&_a]:text-blue-100 [&_a]:underline [&_code]:bg-white/20 [&_code]:px-1 [&_code]:rounded'
                                  : '',
                              )}
                            >
                              <ClaudeContentRenderer
                                jsonContent={msg.json_content}
                                fallbackContent={msg.content}
                                askUserHandler={askUserHandlerForMsg}
                              />
                            </div>
                          ) : (
                            // 没有 json_content，使用原来的 Markdown 渲染
                            <div
                              className={cn(
                                'text-sm break-words prose prose-sm max-w-none',
                                msg.sender_id === 'user'
                                  ? 'prose-invert prose-p:my-1 prose-ul:my-1 prose-ol:my-1 [&_a]:text-blue-100 [&_a]:underline [&_code]:bg-white/20 [&_code]:px-1 [&_code]:rounded'
                                  : '',
                              )}
                            >
                              <ReactMarkdown
                                remarkPlugins={[remarkGfm]}
                                components={{
                                  p: ({children,...props}) => {
                                    return <span className="" {...props} >{children}</span>;
                                  },
                                  code({ node, inline, className, children, ...props }: any) {
                                    const match = /language-(\w+)/.exec(className || '');
                                    return !inline && match ? (
                                      <SyntaxHighlighter
                                        style={syntaxTheme}
                                        language={match[1]}
                                        PreTag="div"
                                        customStyle={{ margin: 0 }}
                                        {...props}
                                      >
                                        {String(children).replace(/\n$/, '')}
                                      </SyntaxHighlighter>
                                    ) : (
                                      <code className={className} {...props}>
                                        {children}
                                      </code>
                                    );
                                  },
                                }}
                              >
                                {displayMentionContent(String(msg.content ?? ''))}
                              </ReactMarkdown>
                            </div>
                          )
                        )}
                      </div>
                        );
                      })()}
                    </div>
                  </div>
                );
              })}
            </div>

            {/* 底部哨兵，用于自动滚动定位 */}
            <div ref={messagesBottomRef} className="h-1" />
          </ScrollArea>
        )}
      </div>

      {/* 拖拽分隔条 */}
      <div
        className={cn(
          'h-1 bg-gray-200 cursor-row-resize hover:bg-blue-400 transition-colors flex-shrink-0',
          isDragging && 'bg-blue-500',
        )}
        onMouseDown={handleDividerMouseDown}
      />

      {/* 下部分：输入工具栏 */}
      <div
        className="flex-shrink-0 overflow-visible flex flex-1 flex-col"
        style={{ height: `${100 - dividerPosition}%` }}
      >
        {/* 群聊说明：不 @ 时全员讨论 → Team Lead 整合最佳方案 */}
        <div className="flex items-center gap-2 px-4 py-1.5 border-t border-gray-100 bg-gray-50/80 text-xs text-gray-500">
          <Info className="w-3.5 h-3.5 flex-shrink-0 text-gray-400" />
          <span>
            不 @ 某人时，全体成员会参与讨论多轮，最后由 Team Lead 整合成一条最佳方案给您。
          </span>
        </div>
        {/* 底部输入工具栏 */}
        <div className="h-12 border-t flex items-center px-4 gap-2">
          <div className="flex items-center gap-1">
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <Smile className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <Scissors className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <Image className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <FileVideo className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <ListTodo className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <FolderPlus className="w-4 h-4" />
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <MoreHorizontal className="w-4 h-4" />
            </motion.button>
          </div>

          <div className="flex-1" />

          <div className="flex items-center gap-2">
            <motion.button
              whileHover={{ scale: 1.02 }}
              whileTap={{ scale: 0.98 }}
              onClick={() => handleSendMessage('请按 GSDT 流程帮我初始化新项目，下一步该执行什么命令？', 'sonnet')}
              disabled={isSending}
              className="h-8 px-3 bg-amber-500 text-white rounded-md flex items-center gap-1.5 text-sm hover:bg-amber-600 disabled:opacity-50"
              title="由 PM/Team Lead 建议在 Cursor 中执行 /gsdt:new-project 初始化 GSDT 项目"
            >
              <Sparkles className="w-3.5 h-3.5" />
              GSDT 引导
            </motion.button>
            <motion.button
              whileHover={{ scale: 1.02 }}
              whileTap={{ scale: 0.98 }}
              className="h-8 px-3 bg-blue-500 text-white rounded-md flex items-center gap-1.5 text-sm"
            >
              <Zap className="w-3.5 h-3.5" />
              快速会议
            </motion.button>
            <motion.button whileHover={{ scale: 1.1 }} className="w-8 h-8 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
              <BookOpen className="w-4 h-4" />
            </motion.button>
          </div>
        </div>

        <div className="w-full flex-1 px-0">
          <FloatingPromptInput
            onSend={handleSendMessage}
            projectId={selectedProject.project_id}
            projectPath={selectedProject.workspace_path}
            isLoading={isSending}
            disabled={false}
          />
        </div>
      </div>
    </div>
  );
};
