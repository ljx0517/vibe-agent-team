import { describe, expect, test } from 'bun:test';
import { parseClaudeContent } from '@/lib/api';

describe('parseClaudeContent — AskUserQuestion 显示', () => {
  test('result + permission_denials 合成 tool_use 与 result 文本', () => {
    const json = JSON.stringify({
      type: 'result',
      result: '需要授权：Answer questions?',
      permission_denials: [
        {
          tool_name: 'AskUserQuestion',
          tool_use_id: 'call_abc_1',
          tool_input: {
            questions: [
              {
                question: '方向?',
                multiSelect: false,
                options: [{ label: 'A' }, { label: 'B' }],
              },
            ],
          },
        },
      ],
    });
    const blocks = parseClaudeContent(json);
    expect(blocks.length).toBe(2);
    const tu = blocks[0];
    expect(tu?.type).toBe('tool_use');
    if (tu?.type !== 'tool_use') throw new Error('expected tool_use');
    expect(tu.id).toBe('call_abc_1');
    expect(tu.name).toBe('AskUserQuestion');
    expect((tu.input as { questions?: unknown }).questions).toBeDefined();

    const text = blocks[1];
    expect(text?.type).toBe('text');
    if (text?.type !== 'text') throw new Error('expected text');
    expect(text.text).toContain('需要授权');
  });

  test('message.content 中的 tool_use 原样解析', () => {
    const json = JSON.stringify({
      message: {
        content: [
          {
            type: 'tool_use',
            id: 'tu-2',
            name: 'AskUserQuestion',
            input: {
              questions: [{ question: 'Q', options: [{ label: 'L' }] }],
            },
          },
        ],
      },
    });
    const blocks = parseClaudeContent(json);
    expect(blocks).toHaveLength(1);
    const b = blocks[0];
    expect(b?.type).toBe('tool_use');
    if (b?.type !== 'tool_use') throw new Error('expected tool_use');
    expect(b.name).toBe('AskUserQuestion');
  });

  test('user 类型不渲染（避免把用户消息当助手块）', () => {
    expect(parseClaudeContent(JSON.stringify({ type: 'user', message: {} }))).toEqual([]);
  });
});
