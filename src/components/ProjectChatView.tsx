import React, { useEffect, useRef, useState } from 'react';
import { motion } from 'framer-motion';
import { listen } from '@tauri-apps/api/event';
import {
  MessageSquare, Smile, Scissors, Image, FileVideo,
  ListTodo, FolderPlus, MoreHorizontal, Zap, BookOpen, ListChecks, Sparkles,
} from 'lucide-react';
import { Loader2 } from 'lucide-react';
import { cn } from '@/lib/utils';
import { ScrollArea } from '@/components/ui/scroll-area';
import { ICON_MAP } from './IconPicker';
import { FloatingPromptInput } from './FloatingPromptInput';
import { ThinkingWidget } from './ToolWidgets';
import { api, type Message } from '@/lib/api';

/** 用于列表展示的消息，可带前端仅有的「发送中」状态 */
type DisplayMessage = Message & { _sending?: boolean };

// ── 共享类型（ThreeLevelLayout 会从此处导入） ──────────────────────────────

export interface ProjectInfo {
  project_id: string;
  project_name: string;
  workspace_id: string;
  workspace_path: string;
  initializing?: boolean;
  progress?: { step: string; message: string } | null;
}

export interface Member {
  id: string;
  projectAgentId?: string;
  name: string;
  avatar?: string;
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
  selectedProject,
}) => {
  const PAGE_SIZE = 20;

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

  // ── 拖拽分隔条 ────────────────────────────────────────────────────────────
  const [dividerPosition, setDividerPosition] = useState(70);
  const [isDragging, setIsDragging] = useState(false);

  // ── 发送消息（乐观更新：先显示「发送中」，成功后再替换为后端返回的消息）──
  const handleSendMessage = async (text: string, _model: 'sonnet' | 'opus') => {
    if (!text.trim()) return;
    const optimisticId = `opt-${Date.now()}`;
    const optimisticMsg: DisplayMessage = {
      id: optimisticId,
      project_id: projectId,
      sender_id: 'user',
      sender_name: 'You',
      target_id: '',
      target_name: undefined,
      content: text.trim(),
      message_type: 'user',
      created_at: new Date().toISOString(),
      _sending: true,
    };
    setMessages(prev => [...prev, optimisticMsg]);
    shouldAutoScrollRef.current = true;
    setIsSending(true);
    try {
      const sentMessage = await api.sendMessage(projectId, text.trim());
      setMessages(prev =>
        prev.map(m => (m.id === optimisticId ? { ...sentMessage } : m))
      );
      shouldAutoScrollRef.current = true;
    } catch (error) {
      console.error('Failed to send message:', error);
      setMessages(prev => prev.filter(m => m.id !== optimisticId));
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

    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    shouldAutoScrollRef.current = distanceFromBottom < 100;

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
        hasMoreMessagesRef.current = false;
        oldestCreatedAtRef.current = null;
        shouldAutoScrollRef.current = true;

        const result = await api.getMessages(projectId, PAGE_SIZE);
        setMessages(result.messages);
        hasMoreMessagesRef.current = result.has_more;
        oldestCreatedAtRef.current = result.oldest_created_at;
        setHasMoreMessages(result.has_more);
      } catch (error) {
        console.error('Failed to fetch messages:', error);
        setMessages([]);
      } finally {
        setLoadingMessages(false);
      }
    };

    fetchMessages();

    let unlisten: (() => void) | undefined;
    const setupListener = async () => {
      unlisten = await listen<Message>('new-message', (event) => {
        if (event.payload.project_id !== projectId) return;
        // Dedupe by id so the same message is not shown twice (e.g. duplicate emit or same payload processed twice)
        setMessages(prev =>
          prev.some((m) => m.id === event.payload.id) ? prev : [...prev, event.payload]
        );
        shouldAutoScrollRef.current = true;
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

  // ── 渲染 ─────────────────────────────────────────────────────────────────

  return (
    <div
      className="flex-1 flex flex-col overflow-hidden"
      id="main-content-container"
    >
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
                    <div className="flex-shrink-0">
                      <div className={cn(
                        'w-8 h-8 rounded-full flex items-center justify-center text-white',
                        msg.sender_id === 'user'
                          ? 'bg-blue-500'
                          : isAgentToAgent
                            ? 'bg-gradient-to-br from-purple-400 to-orange-400'
                            : 'bg-gradient-to-br from-green-300 to-blue-300',
                      )}>
                        {msg.sender_avatar && ICON_MAP[msg.sender_avatar] ? (
                          React.createElement(ICON_MAP[msg.sender_avatar], { className: 'w-5 h-5' })
                        ) : (
                          <span className="text-sm">{msg.sender_name?.charAt(0) || '?'}</span>
                        )}
                      </div>
                    </div>

                    {/* 消息内容 */}
                    <div className={cn(
                      'flex flex-col max-w-[70%]',
                      msg.sender_id === 'user' ? 'items-end' : 'items-start',
                    )}>
                      <div className="flex items-center gap-2 mb-1">
                        {isAgentToAgent && (
                          <span className="text-xs font-semibold text-purple-500 bg-purple-50 px-1.5 py-0.5 rounded">
                            Agent
                          </span>
                        )}
                        <span className={cn(
                          'text-xs font-medium',
                          isAgentToAgent ? 'text-purple-600' : 'text-gray-600',
                        )}>
                          {senderLabel}
                        </span>
                        <span className="text-xs text-gray-400">
                          {new Date(msg.created_at).toLocaleTimeString()}
                        </span>
                        {(msg as DisplayMessage)._sending && (
                          <span className="text-xs text-amber-500 flex items-center gap-1">
                            <Loader2 className="w-3 h-3 animate-spin" />
                            发送中
                          </span>
                        )}
                      </div>
                      <div
                        className={cn(
                          'rounded-lg px-4 py-2 w-full',
                          msg.sender_id === 'user'
                            ? 'bg-blue-500 text-white'
                            : isAgentToAgent
                              ? 'bg-purple-50 text-purple-900 border border-purple-200'
                              : msg.message_type === 'thinking'
                                ? 'bg-yellow-100 text-yellow-800'
                                : 'bg-gray-100 text-gray-800',
                        )}
                      >
                        {msg.message_type === 'thinking' ? (
                          <ThinkingWidget thinking={msg.content} />
                        ) : (
                          <p className="text-sm whitespace-pre-wrap break-words">{msg.content}</p>
                        )}
                      </div>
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
              onClick={() => handleSendMessage('请按 BMAD 阶段告诉我下一步该执行什么命令', 'sonnet')}
              disabled={isSending}
              className="h-8 px-3 bg-emerald-600 text-white rounded-md flex items-center gap-1.5 text-sm hover:bg-emerald-700 disabled:opacity-50"
              title="由 PM 按 BMAD 阶段给出下一步命令（如 /bmad-create-prd）"
            >
              <ListChecks className="w-3.5 h-3.5" />
              BMAD 引导
            </motion.button>
            <motion.button
              whileHover={{ scale: 1.02 }}
              whileTap={{ scale: 0.98 }}
              onClick={() => handleSendMessage('请按 GSD 流程帮我初始化新项目，下一步该执行什么命令？', 'sonnet')}
              disabled={isSending}
              className="h-8 px-3 bg-amber-500 text-white rounded-md flex items-center gap-1.5 text-sm hover:bg-amber-600 disabled:opacity-50"
              title="由 PM/Team Lead 建议在 Cursor 中执行 /gsd:new-project 初始化 GSD 项目"
            >
              <Sparkles className="w-3.5 h-3.5" />
              GSD 引导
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
