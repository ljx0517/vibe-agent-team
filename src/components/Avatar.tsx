import React from 'react';
import { cn } from '@/lib/utils';
import { ICON_MAP } from './IconPicker';

export type AvatarVariant = 'user' | 'agent' | 'agent-to-agent';

export interface AvatarProps {
  /**
   * 头像内容，支持多种形式（优先级从高到低）：
   * - 图片 URL：以 http(s):、data:、/ 开头时渲染为 <img>
   * - Font 图标：为 ICON_MAP 的 key 时渲染 Lucide 图标
   * - 颜色值：以 # 开头的 hex 仅用作背景，不当作首字母/文本显示（与 backgroundColor 一致）
   * - Emoji/文本：其它非空字符串直接渲染
   * - 以上皆否时使用 name 首字母
   */
  avatar?: string;
  /** 展示名，无有效 avatar 时用于首字母回退（绝不使用 color 字段当名字） */
  name: string;
  /** 样式变体：用户 / 普通 Agent / Agent 对 Agent；有 backgroundColor 时会被覆盖 */
  variant?: AvatarVariant;
  /** 可选。teammate/agent 的 color 字段，用作圆形背景色，避免把颜色当首字母显示 */
  backgroundColor?: string;
  /** 外层 class，如控制尺寸 */
  className?: string;
  /** 图标尺寸 class，默认 w-5 h-5（仅 Font 图标生效） */
  iconClassName?: string;
}

const variantStyles: Record<AvatarVariant, string> = {
  user: 'bg-blue-500',
  agent: 'bg-gradient-to-br from-green-300 to-blue-300',
  'agent-to-agent': 'bg-gradient-to-br from-purple-400 to-orange-400',
};

function isImageUrl(value: string): boolean {
  return (
    value.startsWith('http://') ||
    value.startsWith('https://') ||
    value.startsWith('data:') ||
    value.startsWith('/')
  );
}

/** 颜色值（如 agent.color）：仅作背景用，不当作首字母/文本显示 */
function isColorValue(value: string): boolean {
  return value.startsWith('#') && /^#[0-9A-Fa-f]{3,8}$/.test(value);
}

/**
 * 统一头像组件：聊天消息、成员列表、Agent 选择器等处复用。
 * 兼容：图片 URL、Font 图标（ICON_MAP）、Emoji/文本、首字母；按 variant 应用一致背景样式。
 */
export const Avatar: React.FC<AvatarProps> = ({
  avatar,
  name,
  variant = 'agent',
  backgroundColor,
  className,
  iconClassName = 'w-5 h-5',
}) => {
  const initial = name?.charAt(0) || '?';

  // 1. 图片 URL：渲染为 img
  const showImage = avatar && isImageUrl(avatar);
  // 2. Font 图标：ICON_MAP 的 key
  const IconComponent = avatar && !showImage && ICON_MAP[avatar] ? ICON_MAP[avatar] : null;
  // 3. 颜色值（如误传的 agent.color）：仅作背景，内容用首字母，不把颜色当首字母显示
  const avatarAsColor = avatar && !showImage && !IconComponent && isColorValue(avatar);
  // 4. Emoji 或其它文本
  const showTextOrEmoji = avatar && !showImage && !IconComponent && !avatarAsColor;
  // 背景：优先显式 backgroundColor（agent/teammate 的 color 字段），其次 avatar 为 hex 时用 avatar，否则用 variant
  const effectiveBg = backgroundColor ?? (avatarAsColor ? avatar : null);
  const wrapperClass = effectiveBg ? undefined : variantStyles[variant];
  const wrapperStyle = effectiveBg ? { backgroundColor: effectiveBg } : undefined;

  return (
    <div
      className={cn(
        'flex-shrink-0 w-8 h-8 rounded-full flex items-center justify-center text-white overflow-hidden',
        wrapperClass,
        className
      )}
      style={wrapperStyle}
    >
      {showImage ? (
        <img
          src={avatar}
          alt=""
          className="w-full h-full object-cover"
        />
      ) : IconComponent ? (
        React.createElement(IconComponent, { className: iconClassName })
      ) : showTextOrEmoji ? (
        <span className="text-base leading-none">{avatar}</span>
      ) : (
        <span className="text-sm">{initial}</span>
      )}
    </div>
  );
};
