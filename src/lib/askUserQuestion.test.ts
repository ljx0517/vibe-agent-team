import { describe, expect, test } from 'bun:test';
import {
  buildAnsweredToolUseMap,
  buildAskUserAnswerKey,
  buildAskUserQuestionReceiptText,
  describeAskUserAnsweredState,
  buildAskUserQuestionPayload,
  getAskUserAnsweredStateLabel,
  getVibeTeammateRunIdFromJsonContent,
  normalizeAskUserQuestions,
} from '@/lib/askUserQuestion';

describe('normalizeAskUserQuestions', () => {
  test('drops non-array and empty', () => {
    expect(normalizeAskUserQuestions(undefined)).toEqual([]);
    expect(normalizeAskUserQuestions(null)).toEqual([]);
    expect(normalizeAskUserQuestions({})).toEqual([]);
    expect(normalizeAskUserQuestions('x')).toEqual([]);
  });

  test('filters questions without text or without valid option labels', () => {
    expect(
      normalizeAskUserQuestions([
        { question: '', options: [{ label: 'A' }] },
        { question: 'Q?', options: [] },
        { question: 'Q?', options: [{ label: '' }] },
      ]),
    ).toEqual([]);
  });

  test('keeps header, multiSelect, descriptions', () => {
    const [q] = normalizeAskUserQuestions([
      {
        question: 'Choose',
        header: 'SECTION',
        multiSelect: true,
        options: [
          { label: 'One', description: 'd1' },
          { label: 'Two' },
        ],
      },
    ]);
    expect(q?.question).toBe('Choose');
    expect(q?.header).toBe('SECTION');
    expect(q?.multiSelect).toBe(true);
    expect(q?.options).toEqual([
      { label: 'One', description: 'd1' },
      { label: 'Two', description: undefined },
    ]);
  });
});

describe('buildAskUserQuestionPayload', () => {
  const qs = normalizeAskUserQuestions([
    {
      question: '单选?',
      multiSelect: false,
      options: [{ label: 'X' }, { label: 'Y' }],
    },
    {
      question: '多选?',
      multiSelect: true,
      options: [{ label: 'P' }, { label: 'Q' }],
    },
  ]);
  if (qs.length !== 2) throw new Error('fixture');

  test('rejects incomplete single-select', () => {
    const r = buildAskUserQuestionPayload(qs, { 0: '', 1: ['P'] });
    expect(r.ok).toBe(false);
    if (r.ok) throw new Error('expected err');
    expect(r.error).toContain('请回答所有问题');
  });

  test('rejects empty multi-select', () => {
    const r = buildAskUserQuestionPayload(qs, { 0: 'X', 1: [] });
    expect(r.ok).toBe(false);
    if (r.ok) throw new Error('expected err');
    expect(r.error).toContain('多选题');
  });

  test('serializes answers keyed by question text; multi-select joined with comma', () => {
    const r = buildAskUserQuestionPayload(qs, { 0: 'Y', 1: ['P', 'Q'] });
    expect(r.ok).toBe(true);
    if (!r.ok) throw new Error('expected ok');
    const parsed = JSON.parse(r.payload) as {
      questions: unknown[];
      answers: Record<string, string>;
    };
    expect(parsed.answers['单选?']).toBe('Y');
    expect(parsed.answers['多选?']).toBe('P, Q');
    expect(parsed.questions).toHaveLength(2);
    expect((parsed.questions[0] as { question: string }).question).toBe('单选?');
  });
});

describe('buildAskUserQuestionReceiptText', () => {
  test('formats answers into concise receipt bullets', () => {
    const payload = JSON.stringify({
      questions: [
        { question: '你希望程序支持捕获哪些类型的窗口？', header: '实现范围' },
        { question: 'CRT 效果需要多逼真？', header: 'CRT 效果' },
      ],
      answers: {
        '你希望程序支持捕获哪些类型的窗口？': '完整版',
        'CRT 效果需要多逼真？': '完整效果',
      },
    });

    expect(buildAskUserQuestionReceiptText(payload)).toBe(
      '已选择：\n- 实现范围：完整版\n- CRT 效果：完整效果',
    );
  });

  test('falls back to generic text for invalid payload', () => {
    expect(buildAskUserQuestionReceiptText('not-json')).toBe('已提交选择');
  });
});

describe('answered AskUserQuestion persistence helpers', () => {
  test('buildAskUserAnswerKey combines session and tool ids', () => {
    expect(buildAskUserAnswerKey('pa-1', 'tool-1')).toBe('pa-1::tool-1');
  });

  test('getVibeTeammateRunIdFromJsonContent reads host-injected run id', () => {
    expect(getVibeTeammateRunIdFromJsonContent(undefined)).toBeUndefined();
    expect(getVibeTeammateRunIdFromJsonContent('')).toBeUndefined();
    expect(
      getVibeTeammateRunIdFromJsonContent(
        JSON.stringify({ type: 'assistant', _vibe_teammate_run_id: 'task:pa-1:tid-1' }),
      ),
    ).toBe('task:pa-1:tid-1');
    expect(getVibeTeammateRunIdFromJsonContent('not-json')).toBeUndefined();
  });

  test('buildAnsweredToolUseMap builds lookup table for persisted answers', () => {
    expect(
      buildAnsweredToolUseMap([
        { session_id: 'pa-1', tool_use_id: 'tool-1' },
        { session_id: 'pa-2', tool_use_id: 'tool-9' },
      ]),
    ).toEqual({
      'pa-1::tool-1': true,
      'pa-2::tool-9': true,
    });
  });
});

describe('answered AskUserQuestion progress state', () => {
  const answeredMap = { 'pa-1::tool-1': true };

  test('returns pending when user answered but agent has not replied later', () => {
    expect(
      describeAskUserAnsweredState({
        sessionId: 'pa-1',
        toolUseId: 'tool-1',
        senderId: 'agent-1',
        questionCreatedAt: '2026-04-06T10:00:00.000Z',
        answeredToolUseIds: answeredMap,
        messages: [],
        memberStatus: 'running',
      }),
    ).toBe('pending');
    expect(getAskUserAnsweredStateLabel('pending')).toContain('正在继续处理');
  });

  test('returns continued when same agent sent later visible reply', () => {
    expect(
      describeAskUserAnsweredState({
        sessionId: 'pa-1',
        toolUseId: 'tool-1',
        senderId: 'agent-1',
        questionCreatedAt: '2026-04-06T10:00:00.000Z',
        answeredToolUseIds: answeredMap,
        messages: [
          {
            sender_id: 'agent-1',
            created_at: '2026-04-06T10:00:05.000Z',
            message_type: 'response',
          },
        ],
        memberStatus: 'running',
      }),
    ).toBe('continued');
    expect(getAskUserAnsweredStateLabel('continued')).toContain('已继续回复');
  });

  test('prefers completed or ended member status over generic pending', () => {
    expect(
      describeAskUserAnsweredState({
        sessionId: 'pa-1',
        toolUseId: 'tool-1',
        senderId: 'agent-1',
        questionCreatedAt: '2026-04-06T10:00:00.000Z',
        answeredToolUseIds: answeredMap,
        messages: [],
        memberStatus: 'completed',
      }),
    ).toBe('completed');
    expect(getAskUserAnsweredStateLabel('completed')).toContain('已完成后续处理');

    expect(
      describeAskUserAnsweredState({
        sessionId: 'pa-1',
        toolUseId: 'tool-1',
        senderId: 'agent-1',
        questionCreatedAt: '2026-04-06T10:00:00.000Z',
        answeredToolUseIds: answeredMap,
        messages: [],
        memberStatus: 'stopped',
      }),
    ).toBe('stopped');
    expect(getAskUserAnsweredStateLabel('stopped')).toContain('会话已结束');
  });

  test('returns unanswered when persisted answer key is missing', () => {
    expect(
      describeAskUserAnsweredState({
        sessionId: 'pa-1',
        toolUseId: 'tool-x',
        senderId: 'agent-1',
        questionCreatedAt: '2026-04-06T10:00:00.000Z',
        answeredToolUseIds: answeredMap,
        messages: [],
        memberStatus: 'running',
      }),
    ).toBe('unanswered');
  });
});
