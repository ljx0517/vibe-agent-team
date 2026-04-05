import { describe, expect, test } from 'bun:test';
import {
  buildAskUserQuestionPayload,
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
