import { describe, expect, test } from 'bun:test';
import {
  getNextProjectChatAutoScroll,
  isProjectChatNearBottom,
} from '@/lib/projectChatScroll';

describe('project chat auto-scroll policy', () => {
  test('treats users away from bottom as preserve-position', () => {
    expect(
      isProjectChatNearBottom({
        scrollTop: 400,
        scrollHeight: 1200,
        clientHeight: 600,
      }),
    ).toBe(false);
  });

  test('keeps auto-scroll enabled when already near bottom', () => {
    expect(
      isProjectChatNearBottom({
        scrollTop: 520,
        scrollHeight: 1200,
        clientHeight: 600,
      }),
    ).toBe(true);
  });

  test('preserves disabled auto-scroll when new messages append', () => {
    expect(
      getNextProjectChatAutoScroll({
        previousShouldAutoScroll: false,
        reason: 'message-appended',
      }),
    ).toBe(false);
  });

  test('resets auto-scroll after an initial load jump to bottom', () => {
    expect(
      getNextProjectChatAutoScroll({
        previousShouldAutoScroll: false,
        reason: 'initial-load',
      }),
    ).toBe(true);
  });

  test('re-enables auto-scroll when the user intentionally appends a message', () => {
    expect(
      getNextProjectChatAutoScroll({
        previousShouldAutoScroll: false,
        reason: 'user-initiated-append',
      }),
    ).toBe(true);
  });
});
