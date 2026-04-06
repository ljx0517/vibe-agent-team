/**
 * AskUserQuestion（CLI / permission_denials）题目规范化与提交 payload 构建 —— 供 ProjectChatView 与单元测试共用。
 */

/** AskUserQuestion 工具的一道题 */
export interface AskUserQuestionItem {
  question: string;
  header?: string;
  multiSelect?: boolean;
  options: Array<{ label: string; description?: string }>;
}

export interface AnsweredToolUseLike {
  session_id: string;
  tool_use_id: string;
}

export type AskUserMemberStatus = 'pending' | 'running' | 'completed' | 'stopped' | 'error';

export type AskUserAnsweredState =
  | 'unanswered'
  | 'pending'
  | 'continued'
  | 'completed'
  | 'stopped'
  | 'error';

export interface AskUserProgressMessageLike {
  sender_id: string;
  created_at: string;
  message_type: string;
}

export interface DescribeAskUserAnsweredStateInput {
  sessionId: string;
  toolUseId: string;
  senderId: string;
  questionCreatedAt: string;
  answeredToolUseIds: Record<string, boolean>;
  messages: AskUserProgressMessageLike[];
  memberStatus?: AskUserMemberStatus;
}

export function buildAskUserAnswerKey(sessionId: string, toolUseId: string): string {
  return `${sessionId}::${toolUseId}`;
}

/**
 * 从项目聊天消息的 `json_content` 读取宿主注入的 stdin 目标（主进程 `project_agent_id` 或 `task:…` 子进程）。
 * 用于在「主进程与子进程同时存在」时把 AskUserQuestion 答案发到发起工具调用的那一侧。
 */
export function getVibeTeammateRunIdFromJsonContent(jsonContent: string | undefined): string | undefined {
  if (!jsonContent?.trim()) return undefined;
  try {
    const parsed = JSON.parse(jsonContent) as { _vibe_teammate_run_id?: unknown };
    const id = parsed._vibe_teammate_run_id;
    return typeof id === 'string' && id.length > 0 ? id : undefined;
  } catch {
    return undefined;
  }
}

export function buildAnsweredToolUseMap(
  records: AnsweredToolUseLike[],
): Record<string, boolean> {
  const answered: Record<string, boolean> = {};
  for (const record of records) {
    if (!record?.session_id || !record?.tool_use_id) continue;
    answered[buildAskUserAnswerKey(record.session_id, record.tool_use_id)] = true;
  }
  return answered;
}

export function buildAskUserQuestionReceiptText(payload: string): string {
  try {
    const parsed = JSON.parse(payload) as {
      questions?: Array<{ question?: string; header?: string }>;
      answers?: Record<string, string>;
    };
    const questions = Array.isArray(parsed.questions) ? parsed.questions : [];
    const answers =
      parsed.answers && typeof parsed.answers === 'object' ? parsed.answers : {};

    const lines = questions
      .map((question) => {
        const questionText = String(question?.question ?? '').trim();
        if (!questionText) return null;
        const answer = String(answers[questionText] ?? '').trim();
        if (!answer) return null;
        const title = String(question?.header ?? '').trim() || questionText;
        return `- ${title}：${answer.replace(/\s+/g, ' ')}`;
      })
      .filter((line): line is string => Boolean(line));

    return lines.length > 0 ? `已选择：\n${lines.join('\n')}` : '已提交选择';
  } catch {
    return '已提交选择';
  }
}

function isCreatedAfter(left: string, right: string): boolean {
  const leftTs = Date.parse(left);
  const rightTs = Date.parse(right);
  if (!Number.isNaN(leftTs) && !Number.isNaN(rightTs)) {
    return leftTs > rightTs;
  }
  return left > right;
}

export function describeAskUserAnsweredState(
  input: DescribeAskUserAnsweredStateInput,
): AskUserAnsweredState {
  const answeredKey = buildAskUserAnswerKey(input.sessionId, input.toolUseId);
  if (!input.answeredToolUseIds[answeredKey]) {
    return 'unanswered';
  }

  if (input.memberStatus === 'error') return 'error';
  if (input.memberStatus === 'stopped') return 'stopped';
  if (input.memberStatus === 'completed') return 'completed';

  const hasLaterVisibleReply = input.messages.some(
    (message) =>
      message.sender_id === input.senderId &&
      (message.message_type === 'response' || message.message_type === 'synthesis') &&
      isCreatedAfter(message.created_at, input.questionCreatedAt),
  );

  return hasLaterVisibleReply ? 'continued' : 'pending';
}

export function getAskUserAnsweredStateLabel(state: AskUserAnsweredState): string {
  switch (state) {
    case 'pending':
      return '已提交选择，Agent 正在继续处理…';
    case 'continued':
      return '已提交选择，Agent 已继续回复';
    case 'completed':
      return '已提交选择，Agent 已完成后续处理';
    case 'stopped':
      return '已提交选择，本轮会话已结束';
    case 'error':
      return '已提交选择，但 Agent 随后中断';
    default:
      return '已提交选择';
  }
}

/** 规范化 CLI / permission_denials 传入的 questions（容错非数组、缺 options） */
export function normalizeAskUserQuestions(raw: unknown): AskUserQuestionItem[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((q): q is Record<string, unknown> => q != null && typeof q === 'object')
    .map((q) => {
      const opts = q.options;
      const options = Array.isArray(opts)
        ? opts
            .filter((o): o is Record<string, unknown> => o != null && typeof o === 'object')
            .map((o) => ({
              label: String(o.label ?? ''),
              description: o.description != null ? String(o.description) : undefined,
            }))
            .filter((o) => o.label.length > 0)
        : [];
      return {
        question: String(q.question ?? ''),
        header: q.header != null ? String(q.header) : undefined,
        multiSelect: Boolean(q.multiSelect),
        options,
      };
    })
    .filter((q) => q.question.length > 0 && q.options.length > 0);
}

/**
 * 与 ProjectChatView 提交逻辑一致：校验选项并序列化为传给 `submitTeammateToolResult` 的 JSON 字符串。
 */
export function buildAskUserQuestionPayload(
  questions: AskUserQuestionItem[],
  selections: Record<number, string | string[]>,
): { ok: true; payload: string } | { ok: false; error: string } {
  for (let i = 0; i < questions.length; i++) {
    const q = questions[i];
    const s = selections[i];
    if (q.multiSelect) {
      const arr = Array.isArray(s) ? s : [];
      if (arr.length === 0) {
        return { ok: false, error: '请回答所有问题（多选题至少选一项）' };
      }
    } else if (typeof s !== 'string' || !s.trim()) {
      return { ok: false, error: '请回答所有问题' };
    }
  }

  const answers: Record<string, string> = {};
  questions.forEach((q, idx) => {
    const s = selections[idx];
    if (q.multiSelect) {
      const arr = Array.isArray(s) ? s : [];
      answers[q.question] = arr.join(', ');
    } else {
      answers[q.question] = typeof s === 'string' ? s : '';
    }
  });

  const payload = JSON.stringify({
    questions: questions.map((q) => ({
      question: q.question,
      header: q.header,
      multiSelect: q.multiSelect,
      options: q.options,
    })),
    answers,
  });

  return { ok: true, payload };
}
