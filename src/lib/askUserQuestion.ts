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
