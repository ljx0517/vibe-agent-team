export const PROJECT_CHAT_AUTO_SCROLL_THRESHOLD_PX = 100;

export interface ProjectChatScrollMetrics {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

export type ProjectChatAutoScrollReason =
  | 'initial-load'
  | 'message-appended'
  | 'user-initiated-append';

export function isProjectChatNearBottom(
  metrics: ProjectChatScrollMetrics,
  thresholdPx = PROJECT_CHAT_AUTO_SCROLL_THRESHOLD_PX,
): boolean {
  const distanceFromBottom = metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight;
  return distanceFromBottom < thresholdPx;
}

export function getNextProjectChatAutoScroll({
  previousShouldAutoScroll,
  reason,
}: {
  previousShouldAutoScroll: boolean;
  reason: ProjectChatAutoScrollReason;
}): boolean {
  if (reason === 'initial-load' || reason === 'user-initiated-append') {
    return true;
  }

  return previousShouldAutoScroll;
}
