import { describe, expect, it } from 'bun:test';
import { parseClaudeContent } from '@/lib/api';

describe('parseClaudeContent — system / task_started', () => {
  it('formats task_started with prompt as markdown text instead of empty blocks', () => {
    const json = JSON.stringify({
      type: 'system',
      subtype: 'task_started',
      task_id: 'a02da38ec4242ce53',
      tool_use_id: 'call_function_nhqe9h9a2u05_1',
      description: 'Design CRT monitor app architecture',
      task_type: 'local_agent',
      prompt: '## 任务标题\n\n正文',
      uuid: 'e401e98a-b49f-4bd4-8439-23675f639203',
      session_id: 'a7cd983d-a499-4c78-9c9d-218e463b048e',
    });
    const blocks = parseClaudeContent(json);
    expect(blocks.length).toBe(1);
    expect(blocks[0].type).toBe('text');
    if (blocks[0].type === 'text') {
      expect(blocks[0].text).toContain('### 任务已开始');
      expect(blocks[0].text).toContain('Design CRT monitor app architecture');
      expect(blocks[0].text).toContain('`a02da38ec4242ce53`');
      expect(blocks[0].text).toContain('local_agent');
      expect(blocks[0].text).toContain('## 任务标题');
    }
  });

  it('system+init still yields no blocks (no raw JSON fallback)', () => {
    expect(
      parseClaudeContent(
        JSON.stringify({
          type: 'system',
          subtype: 'init',
          session_id: 'x',
        }),
      ),
    ).toEqual([]);
  });
});
