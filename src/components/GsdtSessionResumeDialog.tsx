import React, { useState, useEffect } from 'react';
import { api, type UnfinishedGsdtSession } from '@/lib/api';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { AlertTriangle, Play, X, FolderOpen, FileText } from 'lucide-react';
import { Badge } from '@/components/ui/badge';

interface GsdtSessionResumeDialogProps {
  open: boolean;
  sessions: UnfinishedGsdtSession[];
  onResume: (session: UnfinishedGsdtSession) => void;
  onDismiss: () => void;
  onClear: (session: UnfinishedGsdtSession) => void;
}

export const GsdtSessionResumeDialog: React.FC<GsdtSessionResumeDialogProps> = ({
  open,
  sessions,
  onResume,
  onDismiss,
  onClear,
}) => {
  const currentSession = sessions[0]; // 每次只处理一个

  if (!currentSession) return null;

  const getStatusBadge = (status: string) => {
    switch (status) {
      case 'in_progress':
        return <Badge variant="default" className="bg-blue-500">进行中</Badge>;
      case 'testing':
        return <Badge variant="default" className="bg-amber-500">等待测试</Badge>;
      default:
        return <Badge variant="outline">{status}</Badge>;
    }
  };

  return (
    <Dialog open={open} onOpenChange={(isOpen) => !isOpen && onDismiss()}>
      <DialogContent className="sm:max-w-[500px]">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <AlertTriangle className="w-5 h-5 text-amber-500" />
            检测到未完成的 GSDT 会话
          </DialogTitle>
          <DialogDescription>
            App 关闭前有正在进行的任务，是否恢复继续？
          </DialogDescription>
        </DialogHeader>

        <div className="py-4">
          <div className="bg-gray-50 rounded-lg p-4 space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <FolderOpen className="w-4 h-4 text-gray-500" />
                <span className="font-medium">{currentSession.project_name}</span>
              </div>
              {getStatusBadge(currentSession.status)}
            </div>

            <div className="flex items-start gap-2">
              <FileText className="w-4 h-4 text-gray-400 mt-0.5" />
              <div>
                <p className="text-sm font-medium">{currentSession.objective}</p>
                <p className="text-xs text-gray-500 mt-1">
                  阶段: {currentSession.phase_dir} / 计划: {currentSession.plan_id}
                </p>
              </div>
            </div>

            {currentSession.assignee_agent_name && (
              <p className="text-xs text-gray-500">
                执行者: {currentSession.assignee_agent_name}
              </p>
            )}
          </div>

          {sessions.length > 1 && (
            <p className="text-xs text-gray-500 mt-3">
              还有 {sessions.length - 1} 个未完成的任务...
            </p>
          )}
        </div>

        <DialogFooter className="gap-2 sm:justify-between">
          <Button
            variant="outline"
            size="sm"
            onClick={() => onClear(currentSession)}
            className="text-gray-500"
          >
            <X className="w-4 h-4 mr-1" />
            不恢复
          </Button>
          <Button
            size="sm"
            onClick={() => onResume(currentSession)}
            className="bg-emerald-600 hover:bg-emerald-700"
          >
            <Play className="w-4 h-4 mr-1" />
            恢复任务
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

/**
 * 检测并处理未完成的 GSDT 会话恢复
 * 在 App 启动时调用此 hook
 */
export function useGsdtSessionResume(onResumeComplete?: (session: UnfinishedGsdtSession) => void) {
  const [unfinishedSessions, setUnfinishedSessions] = useState<UnfinishedGsdtSession[]>([]);
  const [showResumeDialog, setShowResumeDialog] = useState(false);
  const [isLoading, setIsLoading] = useState(true);

  // 检测未完成的会话
  useEffect(() => {
    const checkUnfinishedSessions = async () => {
      try {
        const sessions = await api.getUnfinishedGsdtSessions();
        if (sessions.length > 0) {
          setUnfinishedSessions(sessions);
          setShowResumeDialog(true);
        }
      } catch (error) {
        console.error('Failed to check unfinished GSDT sessions:', error);
      } finally {
        setIsLoading(false);
      }
    };

    checkUnfinishedSessions();
  }, []);

  // 恢复会话
  const handleResume = async (session: UnfinishedGsdtSession) => {
    setShowResumeDialog(false);
    // 调用回调，让上层组件处理恢复逻辑
    onResumeComplete?.(session);
  };

  // 清除会话（不恢复）
  const handleClear = async (session: UnfinishedGsdtSession) => {
    try {
      await api.clearGsdtSession(session.project_id, session.plan_id);
      setUnfinishedSessions(prev => prev.filter(s => s.plan_id !== session.plan_id));
      // 如果还有更多会话，继续显示
      if (unfinishedSessions.length > 1) {
        setShowResumeDialog(true);
      } else {
        setShowResumeDialog(false);
      }
    } catch (error) {
      console.error('Failed to clear GSDT session:', error);
    }
  };

  // 关闭对话框（暂不处理）
  const handleDismiss = () => {
    setShowResumeDialog(false);
  };

  return {
    isLoading,
    unfinishedSessions,
    showResumeDialog,
    handleResume,
    handleClear,
    handleDismiss,
    ResumeDialog: () => (
      <GsdtSessionResumeDialog
        open={showResumeDialog}
        sessions={unfinishedSessions}
        onResume={handleResume}
        onDismiss={handleDismiss}
        onClear={handleClear}
      />
    ),
  };
}
