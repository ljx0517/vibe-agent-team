import React, { useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  Plus, AlertTriangle, Clock, CheckCircle2, XCircle,
  ChevronDown, Edit2, Trash2, StopCircle, X, Bug, CheckCheck, UserPlus, Layers,
} from 'lucide-react';
import { cn, getRoleLabel } from '@/lib/utils';
import { Button } from '@/components/ui/button';
import { ScrollArea } from '@/components/ui/scroll-area';
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogFooter } from '@/components/ui/dialog';
import {
  api,
  type Task,
  type TaskStatus,
  type TaskChangedPayload,
  type TaskCreatedPayload,
  type GsdPlanWithAssignment,
} from '@/lib/api';

// ── 列配置 ───────────────────────────────────────────────────────────────────

// 状态子列（主看板不再单独设 PBL 列，草稿仅在「普通任务」列内展示）
const STATUS_SUB_COLUMNS: { status: TaskStatus; label: string; color: string; headerBg: string }[] = [
  { status: 'open',        label: '待领取',   color: 'text-blue-500',  headerBg: 'bg-blue-50'   },
  { status: 'in_progress', label: '执行中',   color: 'text-orange-500',headerBg: 'bg-orange-50' },
  { status: 'testing',     label: '测试中',   color: 'text-purple-500',headerBg: 'bg-purple-50' },
  { status: 'completed',   label: '已完成',   color: 'text-green-500', headerBg: 'bg-green-50'  },
  { status: 'interrupted', label: '已中断',   color: 'text-red-500',   headerBg: 'bg-red-50'    },
];
const DRAFT_COLUMN = { status: 'draft' as TaskStatus, label: '草稿', color: 'text-gray-500', headerBg: 'bg-gray-50' };

// ── 看板项（任务 | GSD 计划），用于 Wave 分组展示 ─────────────────────────────

export type BoardItem =
  | { kind: 'task'; data: Task }
  | { kind: 'gsd'; data: GsdPlanWithAssignment };

function getBoardItemWave(item: BoardItem): number | null {
  return item.kind === 'gsd' ? item.data.wave : null;
}

/** 从 GSD 计划中收集 wave 序号并排序，末尾加「普通任务」；无计划时也预先显示空的 Wave 1 列 */
function buildWaveList(gsdPlans: GsdPlanWithAssignment[]): (number | 'task')[] {
  const waves = Array.from(new Set(gsdPlans.map(p => p.wave))).sort((a, b) => a - b);
  if (waves.length === 0) return [1, 'task'];
  return [...waves, 'task'];
}

// ── GSD 计划卡片（仅展示，含 Wave 标签）───────────────────────────────────────

interface GsdPlanCardProps {
  plan: GsdPlanWithAssignment;
}

const GsdPlanCard: React.FC<GsdPlanCardProps> = ({ plan }) => (
  <div className="bg-white rounded-lg border border-slate-200 p-3 shadow-sm">
    <div className="flex items-center gap-1.5 mb-1">
      <span className="text-xs font-medium text-slate-500 bg-slate-100 px-1.5 py-0.5 rounded flex items-center gap-1">
        <Layers className="w-3 h-3" />
        Wave {plan.wave}
      </span>
      {plan.phase_dir && (
        <span className="text-xs text-slate-400 truncate">{plan.phase_dir}/{plan.plan_id}</span>
      )}
    </div>
    <div className="font-medium text-sm text-gray-800 line-clamp-2">
      {plan.objective || plan.plan_id}
    </div>
    {plan.assignee_agent_name && (
      <div className="mt-1.5 text-xs text-gray-500 truncate">
        执行: {plan.assignee_agent_name}
      </div>
    )}
  </div>
);

// ── Props ────────────────────────────────────────────────────────────────────

interface TaskBoardProps {
  projectId: string;
  projectMembers: Array<{ id: string; name: string; role_type?: string; avatar?: string }>;
  onSwitchToChat?: () => void;
}

// ── 计时器 Hook ──────────────────────────────────────────────────────────────

function useElapsedTime(startTimeStr?: string): string {
  const [elapsed, setElapsed] = useState('');

  useEffect(() => {
    if (!startTimeStr) {
      setElapsed('');
      return;
    }
    const startTime = new Date(startTimeStr).getTime();
    const tick = () => {
      const diff = Math.floor((Date.now() - startTime) / 1000);
      const m = Math.floor(diff / 60);
      const s = diff % 60;
      setElapsed(`${m}分${s}秒`);
    };
    tick();
    const id = setInterval(tick, 1000);
    return () => clearInterval(id);
  }, [startTimeStr]);

  return elapsed;
}

// ── InProgressCard（含计时器 + 实时 tool_name）───────────────────────────────

interface InProgressCardProps {
  task: Task;
  onInterrupt: (taskId: string) => void;
  onOpenDetail: (task: Task) => void;
}

const InProgressCard: React.FC<InProgressCardProps> = ({ task, onInterrupt, onOpenDetail }) => {
  const elapsed = useElapsedTime(task.assigned_at);
  const [lastToolName, setLastToolName] = useState<string | null>(null);

  useEffect(() => {
    if (!task.session_id) return;
    let unlisten: (() => void) | undefined;
    const setup = async () => {
      unlisten = await listen<string>(`teammate-output:${task.session_id}`, ({ payload }) => {
        try {
          const json = JSON.parse(payload);
          if (json.type === 'tool_use' && json.name) setLastToolName(json.name);
        } catch { /* ignore non-JSON lines */ }
      });
    };
    setup();
    return () => { if (unlisten) unlisten(); };
  }, [task.session_id]);

  return (
    <div className="bg-white rounded-lg border border-orange-200 p-3 shadow-sm">
      <div
        className="font-medium text-sm text-gray-800 cursor-pointer hover:text-orange-600 line-clamp-2 mb-1"
        onClick={() => onOpenDetail(task)}
      >
        {task.title}
      </div>
      {task.description && (
        <p className="text-xs text-gray-400 line-clamp-2 mb-2">{task.description}</p>
      )}
      {/* 实时状态 */}
      <div className="bg-orange-50 rounded p-2 mb-2 space-y-1">
        {elapsed && (
          <div className="flex items-center gap-1 text-xs text-orange-600">
            <Clock className="w-3 h-3" />
            <span>已执行 {elapsed}</span>
          </div>
        )}
        {lastToolName && (
          <div className="text-xs text-orange-500 truncate">
            正在调用 <span className="font-mono">{lastToolName}</span>…
          </div>
        )}
      </div>
      <div className="flex items-center justify-between">
        <RoleTypeBadge roleType={task.role_type} assigneeName={task.assignee_agent_name} />
        <Button
          size="sm"
          variant="outline"
          className="text-xs h-6 border-red-300 text-red-500 hover:bg-red-50"
          onClick={() => onInterrupt(task.id)}
        >
          <StopCircle className="w-3 h-3 mr-1" />
          打断执行
        </Button>
      </div>
    </div>
  );
};

// ── TestingCard（含计时器 + 手动判定按钮）────────────────────────────────────

interface TestingCardProps {
  task: Task;
  onPassTest: (taskId: string) => void;
  onFailTest: (task: Task) => void;
  onOpenDetail: (task: Task) => void;
}

const TestingCard: React.FC<TestingCardProps> = ({ task, onPassTest, onFailTest, onOpenDetail }) => {
  const elapsed = useElapsedTime(task.assigned_at);
  const qaRunning = !!task.assignee_project_agent_id;

  return (
    <div className="bg-white rounded-lg border border-purple-200 p-3 shadow-sm">
      <div
        className="font-medium text-sm text-gray-800 cursor-pointer hover:text-purple-600 line-clamp-2 mb-1"
        onClick={() => onOpenDetail(task)}
      >
        {task.title}
      </div>
      {task.description && (
        <p className="text-xs text-gray-400 line-clamp-2 mb-2">{task.description}</p>
      )}
      {qaRunning ? (
        <div className="bg-purple-50 rounded p-2 mb-2 space-y-1">
          <div className="flex items-center gap-1 text-xs text-purple-600">
            <div className="w-2 h-2 rounded-full bg-purple-500 animate-pulse" />
            <span>QA 测试中…</span>
          </div>
          {elapsed && (
            <div className="flex items-center gap-1 text-xs text-purple-400">
              <Clock className="w-3 h-3" />
              <span>{elapsed}</span>
            </div>
          )}
        </div>
      ) : (
        <div className="text-xs text-gray-500 mb-2 bg-gray-50 rounded p-2">
          QA 已完成，请确认测试结果
        </div>
      )}
      <div className="flex gap-2">
        <Button
          size="sm"
          className="flex-1 text-xs h-7 bg-green-500 hover:bg-green-600"
          disabled={qaRunning}
          onClick={() => onPassTest(task.id)}
        >
          <CheckCircle2 className="w-3 h-3 mr-1" />
          测试通过
        </Button>
        <Button
          size="sm"
          variant="outline"
          className="flex-1 text-xs h-7 border-red-300 text-red-500 hover:bg-red-50"
          disabled={qaRunning}
          onClick={() => onFailTest(task)}
        >
          <XCircle className="w-3 h-3 mr-1" />
          测试失败
        </Button>
      </div>
    </div>
  );
};

// ── RoleTypeBadge ─────────────────────────────────────────────────────────────

interface RoleTypeBadgeProps {
  roleType?: string;
  hasMatchingAgent?: boolean;
  assigneeName?: string;
}

const RoleTypeBadge: React.FC<RoleTypeBadgeProps> = ({ roleType, hasMatchingAgent = true, assigneeName }) => {
  if (!roleType) return null;
  return (
    <div className="flex items-center gap-1">
      <span className={cn(
        'text-xs px-1.5 py-0.5 rounded font-medium',
        hasMatchingAgent
          ? 'bg-blue-100 text-blue-600'
          : 'bg-orange-100 text-orange-600',
      )}>
        {!hasMatchingAgent && <AlertTriangle className="w-3 h-3 inline mr-0.5" />}
        {getRoleLabel(roleType, 'zh')}
      </span>
      {assigneeName && (
        <span className="text-xs text-gray-400 truncate max-w-16">{assigneeName}</span>
      )}
    </div>
  );
};

// ── TaskDetailSheet（右侧详情面板）───────────────────────────────────────────

interface TaskDetailSheetProps {
  task: Task | null;
  onClose: () => void;
}

const TaskDetailSheet: React.FC<TaskDetailSheetProps> = ({ task, onClose }) => {
  if (!task) return null;

  const timeline = [
    { label: '创建时间', time: task.created_at },
    { label: '认领时间', time: task.assigned_at },
    { label: '开始执行', time: task.started_execution_at },
    { label: '完成时间', time: task.completed_at },
  ].filter(t => t.time);

  return (
    <div className="fixed inset-0 z-50 flex justify-end" onClick={onClose}>
      <div
        className="w-96 h-full bg-white shadow-2xl border-l flex flex-col"
        onClick={e => e.stopPropagation()}
      >
        {/* 头部 */}
        <div className="p-4 border-b flex items-start justify-between">
          <div className="flex-1 mr-2">
            <h2 className="font-semibold text-gray-800">{task.title}</h2>
            <div className="flex items-center gap-2 mt-1">
              {task.role_type && (
                <span className="text-xs bg-blue-100 text-blue-600 px-1.5 py-0.5 rounded">
                  {getRoleLabel(task.role_type, 'zh')}
                </span>
              )}
              {task.task_type === 'bug' && (
                <span className="text-xs bg-red-100 text-red-600 px-1.5 py-0.5 rounded flex items-center gap-0.5">
                  <Bug className="w-3 h-3" />Bug
                </span>
              )}
            </div>
          </div>
          <button onClick={onClose} className="text-gray-400 hover:text-gray-600">
            <X className="w-5 h-5" />
          </button>
        </div>

        <ScrollArea className="flex-1 p-4 space-y-4">
          {/* 描述 */}
          {task.description && (
            <div>
              <h3 className="text-sm font-medium text-gray-600 mb-1">描述</h3>
              <p className="text-sm text-gray-700 whitespace-pre-wrap">{task.description}</p>
            </div>
          )}

          {/* 执行者 */}
          {task.assignee_agent_name && (
            <div>
              <h3 className="text-sm font-medium text-gray-600 mb-1">执行者</h3>
              <p className="text-sm text-gray-700">{task.assignee_agent_name}</p>
            </div>
          )}

          {/* QA 反馈 */}
          {task.qa_fail_count > 0 && task.qa_notes && (
            <div>
              <h3 className="text-sm font-medium text-orange-600 mb-1">
                QA 反馈（第 {task.qa_fail_count} 次失败）
              </h3>
              <div className="bg-orange-50 border border-orange-200 rounded p-3">
                <p className="text-sm text-orange-800 whitespace-pre-wrap">{task.qa_notes}</p>
              </div>
            </div>
          )}

          {/* 时间线 */}
          {timeline.length > 0 && (
            <div>
              <h3 className="text-sm font-medium text-gray-600 mb-2">时间线</h3>
              <div className="space-y-2">
                {timeline.map(({ label, time }) => (
                  <div key={label} className="flex items-center gap-2">
                    <div className="w-2 h-2 rounded-full bg-blue-400 flex-shrink-0" />
                    <span className="text-xs text-gray-500">{label}</span>
                    <span className="text-xs text-gray-700 ml-auto">
                      {new Date(time!).toLocaleString()}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* 统计 */}
          {(task.crash_count > 0 || task.qa_crash_count > 0 || task.qa_fail_count > 0) && (
            <div>
              <h3 className="text-sm font-medium text-gray-600 mb-1">统计</h3>
              <div className="flex gap-2 flex-wrap">
                {task.crash_count > 0 && (
                  <span className="text-xs bg-gray-100 text-gray-600 px-2 py-1 rounded">
                    开发崩溃 {task.crash_count} 次
                  </span>
                )}
                {task.qa_crash_count > 0 && (
                  <span className="text-xs bg-gray-100 text-gray-600 px-2 py-1 rounded">
                    QA 崩溃 {task.qa_crash_count} 次
                  </span>
                )}
                {task.qa_fail_count > 0 && (
                  <span className="text-xs bg-orange-100 text-orange-600 px-2 py-1 rounded">
                    QA 失败 {task.qa_fail_count} 次
                  </span>
                )}
              </div>
            </div>
          )}
        </ScrollArea>
      </div>
    </div>
  );
};

// ── 新建/编辑 Dialog ──────────────────────────────────────────────────────────

interface TaskFormDialogProps {
  open: boolean;
  onClose: () => void;
  onSubmit: (data: { title: string; description: string; roleType: string }) => void;
  initialData?: { title?: string; description?: string; roleType?: string };
  submitLabel?: string;
  title?: string;
  roleTypeOptions: string[];
}

const TaskFormDialog: React.FC<TaskFormDialogProps> = ({
  open,
  onClose,
  onSubmit,
  initialData = {},
  submitLabel = '创建',
  title = '新建任务',
  roleTypeOptions,
}) => {
  const [formTitle, setFormTitle] = useState(initialData.title || '');
  const [description, setDescription] = useState(initialData.description || '');
  const [roleType, setRoleType] = useState(initialData.roleType || '');

  useEffect(() => {
    if (open) {
      setFormTitle(initialData.title || '');
      setDescription(initialData.description || '');
      setRoleType(initialData.roleType || '');
    }
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const handleSubmit = () => {
    if (!formTitle.trim()) return;
    onSubmit({ title: formTitle.trim(), description, roleType });
  };

  return (
    <Dialog open={open} onOpenChange={v => !v && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <div className="space-y-3 py-2">
          <div>
            <label className="text-sm font-medium text-gray-700">标题 *</label>
            <input
              className="mt-1 w-full border rounded-md px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
              placeholder="请输入任务标题"
              value={formTitle}
              onChange={e => setFormTitle(e.target.value)}
            />
          </div>
          <div>
            <label className="text-sm font-medium text-gray-700">描述（可选）</label>
            <textarea
              className="mt-1 w-full border rounded-md px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 min-h-20 resize-none"
              placeholder="请输入任务描述"
              value={description}
              onChange={e => setDescription(e.target.value)}
            />
          </div>
          <div>
            <label className="text-sm font-medium text-gray-700">角色类型</label>
            <select
              className="mt-1 w-full border rounded-md px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500 bg-white"
              value={roleType}
              onChange={e => setRoleType(e.target.value)}
            >
              <option value="">-- 不指定 --</option>
              {roleTypeOptions.map(r => (
                <option key={r} value={r}>{getRoleLabel(r, 'zh')}</option>
              ))}
            </select>
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>取消</Button>
          <Button onClick={handleSubmit} disabled={!formTitle.trim()}>
            {submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

// ── QA 失败对话框 ─────────────────────────────────────────────────────────────

interface BugDialogProps {
  open: boolean;
  onClose: () => void;
  onSubmit: (bugDescription: string) => void;
}

const BugDialog: React.FC<BugDialogProps> = ({ open, onClose, onSubmit }) => {
  const [bugDescription, setBugDescription] = useState('');

  useEffect(() => {
    if (open) setBugDescription('');
  }, [open]);

  return (
    <Dialog open={open} onOpenChange={v => !v && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>填写测试失败原因</DialogTitle>
        </DialogHeader>
        <div className="py-2">
          <label className="text-sm font-medium text-gray-700">Bug 描述</label>
          <textarea
            className="mt-1 w-full border rounded-md px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-red-500 min-h-28 resize-none"
            placeholder="请描述发现的问题，Agent 修复时将以此为上下文…"
            value={bugDescription}
            onChange={e => setBugDescription(e.target.value)}
          />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>取消</Button>
          <Button
            className="bg-red-500 hover:bg-red-600"
            onClick={() => onSubmit(bugDescription)}
            disabled={!bugDescription.trim()}
          >
            确认失败
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

// ── 主组件 ────────────────────────────────────────────────────────────────────

export const TaskBoard: React.FC<TaskBoardProps> = ({
  projectId,
  projectMembers,
  onSwitchToChat,
}) => {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [gsdPlans, setGsdPlans] = useState<GsdPlanWithAssignment[]>([]);
  const [loading, setLoading] = useState(true);
  const [showCreateDialog, setShowCreateDialog] = useState(false);
  const [editingTask, setEditingTask] = useState<Task | null>(null);
  const [selectedTask, setSelectedTask] = useState<Task | null>(null);
  const [showAllCompleted, setShowAllCompleted] = useState(false);
  const [failingTask, setFailingTask] = useState<Task | null>(null);
  const totalCompletedRef = useRef(0);

  // ── 角色类型选项（去重） ────────────────────────────────────────────────────
  const roleTypeOptions = Array.from(
    new Set(projectMembers.map(m => m.role_type).filter(Boolean) as string[]),
  );

  // ── 是否有匹配 Agent ─────────────────────────────────────────────────────────
  const hasMatchingAgent = (roleType?: string) => {
    if (!roleType) return true;
    return projectMembers.some(m => m.role_type === roleType);
  };

  // ── 初始加载任务与 GSD 计划 ─────────────────────────────────────────────────
  useEffect(() => {
    const load = async () => {
      try {
        setLoading(true);
        const [tasksResult, gsdResult] = await Promise.all([
          api.listTasks(projectId),
          api.listGsdPlans(projectId).catch(() => [] as GsdPlanWithAssignment[]),
        ]);
        setTasks(tasksResult);
        setGsdPlans(gsdResult);
        totalCompletedRef.current = tasksResult.filter(t => t.status === 'completed').length;
      } catch (err) {
        console.error('[TaskBoard] Failed to load tasks:', err);
      } finally {
        setLoading(false);
      }
    };
    load();
  }, [projectId]);

  // ── 事件监听（task-changed / task-created / gsd-assignment） ─────────────────
  useEffect(() => {
    const p1 = listen<TaskChangedPayload>(`task-changed:${projectId}`, ({ payload }) => {
      setTasks(prev => prev.map(t => t.id === payload.task.id ? payload.task : t));
      if (payload.task.status === 'completed') {
        totalCompletedRef.current += 1;
      }
    });
    const p2 = listen<TaskCreatedPayload>(`task-created:${projectId}`, ({ payload }) => {
      setTasks(prev => [...prev, payload.task]);
    });
    const p3 = listen(`gsd-assignment:${projectId}`, () => {
      api.listGsdPlans(projectId).then(setGsdPlans).catch(() => {});
    });
    return () => {
      p1.then(f => f());
      p2.then(f => f());
      p3.then(f => f());
    };
  }, [projectId]);

  // ── 任务操作 ─────────────────────────────────────────────────────────────────

  const handleCreateTask = async (data: { title: string; description: string; roleType: string }) => {
    try {
      await api.createTask({
        projectId,
        title: data.title,
        description: data.description || undefined,
        roleType: data.roleType || undefined,
      });
      setShowCreateDialog(false);
    } catch (err) {
      console.error('[TaskBoard] createTask failed:', err);
    }
  };

  const handleConfirmTask = async (taskId: string) => {
    try {
      const updated = await api.confirmTask(taskId);
      setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
    } catch (err) {
      console.error('[TaskBoard] confirmTask failed:', err);
    }
  };

  const handleDeleteTask = async (taskId: string) => {
    if (!confirm('确认删除该任务？')) return;
    try {
      await api.deleteTask(taskId);
      setTasks(prev => prev.filter(t => t.id !== taskId));
    } catch (err) {
      console.error('[TaskBoard] deleteTask failed:', err);
    }
  };

  const handleInterruptTask = async (taskId: string) => {
    try {
      const updated = await api.interruptTask(taskId);
      setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
    } catch (err) {
      console.error('[TaskBoard] interruptTask failed:', err);
    }
  };

  const handlePassTest = async (taskId: string) => {
    try {
      const updated = await api.completeTesting({ taskId, passed: true });
      setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
    } catch (err) {
      console.error('[TaskBoard] completeTesting(pass) failed:', err);
    }
  };

  const handleFailTest = async (bugDescription: string) => {
    if (!failingTask) return;
    try {
      const updated = await api.completeTesting({
        taskId: failingTask.id,
        passed: false,
        bugDescription,
      });
      setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
    } catch (err) {
      console.error('[TaskBoard] completeTesting(fail) failed:', err);
    } finally {
      setFailingTask(null);
    }
  };

  const handleEditSubmit = async (data: { title: string; description: string; roleType: string }) => {
    if (!editingTask) return;
    try {
      const updated = await api.updateTask({
        taskId: editingTask.id,
        title: data.title,
        description: data.description || undefined,
        roleType: data.roleType || undefined,
      });
      // 如果是中断任务，同时发布
      if (editingTask.status === 'interrupted') {
        const confirmed = await api.confirmTask(updated.id);
        setTasks(prev => prev.map(t => t.id === confirmed.id ? confirmed : t));
      } else {
        setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
      }
      setEditingTask(null);
    } catch (err) {
      console.error('[TaskBoard] updateTask failed:', err);
    }
  };

  const handleLoadAllCompleted = async () => {
    try {
      const all = await api.listTasks(projectId, true);
      setTasks(all);
      setShowAllCompleted(true);
    } catch (err) {
      console.error('[TaskBoard] listTasks(all) failed:', err);
    }
  };

  // ── Wave 主列 + 状态子列：按 wave 与 status 取看板项 ─────────────────────────
  const waveList = buildWaveList(gsdPlans);
  const GSD_STATUSES = ['open', 'in_progress', 'testing', 'completed'] as const;

  const getBoardItemsByWaveAndStatus = (wave: number | 'task', status: TaskStatus): BoardItem[] => {
    if (wave === 'task') {
      return tasks
        .filter(t => t.status === status)
        .map(t => ({ kind: 'task' as const, data: t }));
    }
    const planItems = gsdPlans
      .filter(p => p.wave === wave && GSD_STATUSES.includes(p.status as typeof GSD_STATUSES[number]) && p.status === status)
      .map(p => ({ kind: 'gsd' as const, data: p }));
    return planItems;
  };

  const handleBatchConfirm = async () => {
    try {
      const confirmed = await api.batchConfirmTasks(projectId);
      setTasks(prev => {
        const confirmedIds = new Set(confirmed.map(t => t.id));
        return prev.map(t => confirmedIds.has(t.id) ? confirmed.find(c => c.id === t.id)! : t);
      });
    } catch (err) {
      console.error('[TaskBoard] batchConfirmTasks failed:', err);
    }
  };

  const handleAssignTask = async (taskId: string, projectAgentId: string) => {
    try {
      const updated = await api.assignTask(taskId, projectAgentId);
      setTasks(prev => prev.map(t => t.id === updated.id ? updated : t));
    } catch (err) {
      console.error('[TaskBoard] assignTask failed:', err);
    }
  };

  // ── 统计 ─────────────────────────────────────────────────────────────────────
  const draftCount = tasks.filter(t => t.status === 'draft').length;
  const parsedCount = tasks.filter(t => t.source_message_id).length;

  if (loading) {
    return (
      <div className="flex-1 flex items-center justify-center text-gray-400">
        <div className="text-center">
          <div className="w-8 h-8 border-2 border-blue-500 border-t-transparent rounded-full animate-spin mx-auto mb-2" />
          <p className="text-sm">加载任务中…</p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 flex flex-col overflow-hidden bg-gray-50">
      {/* 顶部工具栏 */}
      <div className="h-12 border-b bg-white flex items-center px-4 gap-3 flex-shrink-0">
        <Button
          size="sm"
          className="h-8 text-xs bg-blue-500 hover:bg-blue-600"
          onClick={() => setShowCreateDialog(true)}
        >
          <Plus className="w-3.5 h-3.5 mr-1" />
          新建任务
        </Button>

        {draftCount > 0 && (
          <Button
            size="sm"
            variant="outline"
            className="h-8 text-xs border-green-300 text-green-600 hover:bg-green-50"
            onClick={handleBatchConfirm}
          >
            <CheckCheck className="w-3.5 h-3.5 mr-1" />
            全部确认 ({draftCount})
          </Button>
        )}

        {parsedCount > 0 && (
          <button
            onClick={onSwitchToChat}
            className="text-xs text-orange-500 bg-orange-50 px-2 py-1 rounded flex items-center gap-1 hover:bg-orange-100"
          >
            <ChevronDown className="w-3 h-3" />
            已解析 {parsedCount} 个任务
          </button>
        )}

        <div className="flex-1" />
        <span className="text-xs text-gray-400">
          共 {tasks.length} 个任务
          {gsdPlans.length > 0 && `、${gsdPlans.length} 个 GSD 计划`}
        </span>
      </div>

      {/* 看板主体：主列按 Wave（Wave 1 | Wave 2 | … | 普通任务），每列内为状态子列；已移除 PBL 列，草稿仅在普通任务列内 */}
      <div className="flex-1 flex overflow-x-auto overflow-y-auto p-4 gap-4">
        {waveList.map((wave) => {
          const waveLabel = wave === 'task' ? '普通任务' : `Wave ${wave}`;
          const statusCols = wave === 'task' ? [DRAFT_COLUMN, ...STATUS_SUB_COLUMNS] : STATUS_SUB_COLUMNS;
          return (
            <div
              key={wave === 'task' ? 'task' : `wave-${wave}`}
              className="flex-shrink-0 flex flex-col bg-white rounded-xl border shadow-sm min-w-[320px]"
            >
              {/* Wave 列头 */}
              <div className="px-3 py-2.5 rounded-t-xl border-b bg-slate-100 flex items-center gap-1.5">
                <Layers className="w-4 h-4 text-slate-600" />
                <span className="font-semibold text-sm text-slate-800">{waveLabel}</span>
              </div>

              {/* 状态子列：横向排列 */}
              <div className="flex flex-1 overflow-x-auto overflow-y-hidden min-h-0">
                {statusCols.map(({ status, label, color, headerBg }) => {
                  const items = getBoardItemsByWaveAndStatus(wave, status);
                  return (
                    <div
                      key={status}
                      className="flex-shrink-0 w-52 flex flex-col border-l first:border-l-0 rounded-b-xl"
                    >
                      <div className={cn('px-2 py-1.5 border-b', headerBg)}>
                        <span className={cn('text-xs font-semibold', color)}>{label}</span>
                        <span className="ml-1 text-xs text-gray-400">({items.length})</span>
                      </div>
                      <ScrollArea className="flex-1 p-2 min-h-[120px]">
                        <div className="space-y-2">
                          {items.map(item =>
                            item.kind === 'task' ? (
                              <TaskCardWrapper
                                key={`task-${item.data.id}`}
                                task={item.data}
                                hasMatchingAgent={hasMatchingAgent}
                                projectMembers={projectMembers}
                                onConfirm={handleConfirmTask}
                                onDelete={handleDeleteTask}
                                onInterrupt={handleInterruptTask}
                                onPassTest={handlePassTest}
                                onFailTest={t => setFailingTask(t)}
                                onEdit={t => setEditingTask(t)}
                                onAssign={handleAssignTask}
                                onOpenDetail={t => setSelectedTask(t)}
                              />
                            ) : (
                              <GsdPlanCard key={`gsd-${item.data.plan_id}`} plan={item.data} />
                            ),
                          )}
                        </div>
                        {wave === 'task' && status === 'completed' && !showAllCompleted && totalCompletedRef.current > 10 && (
                          <button
                            onClick={handleLoadAllCompleted}
                            className="w-full mt-2 text-xs text-gray-400 hover:text-gray-600 py-2 border border-dashed rounded-lg hover:border-gray-400 transition-colors"
                          >
                            查看全部 {totalCompletedRef.current} 条
                          </button>
                        )}
                      </ScrollArea>
                    </div>
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>

      {/* 新建任务弹窗 */}
      <TaskFormDialog
        open={showCreateDialog}
        onClose={() => setShowCreateDialog(false)}
        onSubmit={handleCreateTask}
        title="新建任务"
        submitLabel="创建"
        roleTypeOptions={roleTypeOptions}
      />

      {/* 编辑任务弹窗 */}
      {editingTask && (
        <TaskFormDialog
          open={!!editingTask}
          onClose={() => setEditingTask(null)}
          onSubmit={handleEditSubmit}
          initialData={{
            title: editingTask.title,
            description: editingTask.description,
            roleType: editingTask.role_type,
          }}
          title="编辑任务"
          submitLabel={editingTask.status === 'interrupted' ? '保存并发布' : '保存'}
          roleTypeOptions={roleTypeOptions}
        />
      )}

      {/* QA 失败弹窗 */}
      <BugDialog
        open={!!failingTask}
        onClose={() => setFailingTask(null)}
        onSubmit={handleFailTest}
      />

      {/* 任务详情 Side Sheet */}
      {selectedTask && (
        <TaskDetailSheet
          task={selectedTask}
          onClose={() => setSelectedTask(null)}
        />
      )}
    </div>
  );
};

// ── TaskCardWrapper（按 status 派发到对应渲染逻辑） ───────────────────────────

interface TaskCardWrapperProps {
  task: Task;
  hasMatchingAgent: (roleType?: string) => boolean;
  projectMembers: TaskBoardProps['projectMembers'];
  onConfirm: (id: string) => void;
  onDelete: (id: string) => void;
  onInterrupt: (id: string) => void;
  onPassTest: (id: string) => void;
  onFailTest: (task: Task) => void;
  onEdit: (task: Task) => void;
  onAssign: (taskId: string, projectAgentId: string) => void;
  onOpenDetail: (task: Task) => void;
}

const TaskCardWrapper: React.FC<TaskCardWrapperProps> = ({
  task,
  hasMatchingAgent,
  projectMembers,
  onConfirm,
  onDelete,
  onInterrupt,
  onPassTest,
  onFailTest,
  onEdit,
  onAssign,
  onOpenDetail,
}) => {
  switch (task.status) {
    case 'in_progress':
      return (
        <InProgressCard
          task={task}
          onInterrupt={onInterrupt}
          onOpenDetail={onOpenDetail}
        />
      );
    case 'testing':
      return (
        <TestingCard
          task={task}
          onPassTest={onPassTest}
          onFailTest={onFailTest}
          onOpenDetail={onOpenDetail}
        />
      );
    default:
      return (
        <GenericTaskCard
          task={task}
          hasMatchingAgent={hasMatchingAgent}
          projectMembers={projectMembers}
          onConfirm={onConfirm}
          onDelete={onDelete}
          onEdit={onEdit}
          onAssign={onAssign}
          onOpenDetail={onOpenDetail}
        />
      );
  }
};

// ── GenericTaskCard（draft / open / completed / interrupted） ─────────────────

interface GenericTaskCardProps {
  task: Task;
  hasMatchingAgent: (roleType?: string) => boolean;
  projectMembers: TaskBoardProps['projectMembers'];
  onConfirm: (id: string) => void;
  onDelete: (id: string) => void;
  onEdit: (task: Task) => void;
  onAssign: (taskId: string, projectAgentId: string) => void;
  onOpenDetail: (task: Task) => void;
}

const GenericTaskCard: React.FC<GenericTaskCardProps> = ({
  task,
  hasMatchingAgent,
  projectMembers,
  onConfirm,
  onDelete,
  onEdit,
  onAssign,
  onOpenDetail,
}) => {
  const [showAssign, setShowAssign] = useState(false);
  const matchingAgent = hasMatchingAgent(task.role_type);

  return (
    <div className={cn(
      'bg-white rounded-lg border p-3 shadow-sm',
      task.status === 'interrupted' && 'border-red-200',
      task.status === 'completed' && 'border-green-100 opacity-80',
    )}>
      {/* 中断警告条 */}
      {task.status === 'interrupted' && (
        <div className="bg-orange-50 border border-orange-200 rounded px-2 py-1.5 mb-2 flex items-start gap-1.5">
          <AlertTriangle className="w-3.5 h-3.5 text-orange-500 mt-0.5 flex-shrink-0" />
          <p className="text-xs text-orange-700">
            {task.crash_count >= 3
              ? '开发阶段连续崩溃 3 次，请检查任务描述或环境配置'
              : task.qa_crash_count >= 3
                ? 'QA 阶段连续崩溃 3 次，请检查测试环境'
                : '描述有误，需完善后重新发布'}
          </p>
        </div>
      )}

      {/* 标题 */}
      <div
        className="font-medium text-sm text-gray-800 cursor-pointer hover:text-blue-600 line-clamp-2 mb-1"
        onClick={() => onOpenDetail(task)}
      >
        {task.task_type === 'bug' && (
          <Bug className="w-3 h-3 inline mr-1 text-red-500" />
        )}
        {task.title}
      </div>

      {/* 描述 */}
      {task.description && (
        <p className="text-xs text-gray-400 line-clamp-2 mb-2">{task.description}</p>
      )}

      {/* open 状态：等待认领提示 + 手动指派 */}
      {task.status === 'open' && (
        <div className="mb-2">
          {task.assignee_agent_name ? (
            <p className="text-xs text-blue-500">
              已指派给 {task.assignee_agent_name}，等待执行…
            </p>
          ) : !matchingAgent ? (
            <div className="flex items-center gap-1 text-xs text-orange-600 bg-orange-50 rounded px-2 py-1">
              <AlertTriangle className="w-3 h-3" />
              项目中无此类型 Agent
            </div>
          ) : (
            <p className="text-xs text-gray-400">
              等待 {getRoleLabel(task.role_type, 'zh')} Agent 认领…
            </p>
          )}
          {task.qa_fail_count > 0 && (
            <span className="text-xs bg-orange-100 text-orange-600 px-1.5 py-0.5 rounded mt-1 inline-block">
              QA 失败 {task.qa_fail_count} 次
            </span>
          )}
          {showAssign && (
            <div className="mt-1 bg-gray-50 border rounded p-2 space-y-1">
              <p className="text-xs text-gray-500 font-medium">指派给：</p>
              {projectMembers
                .filter(m => m.role_type !== 'teamlead' && m.role_type !== 'pm')
                .map(m => (
                  <button
                    key={m.id}
                    className="w-full text-left text-xs px-2 py-1 rounded hover:bg-blue-50 hover:text-blue-600 truncate"
                    onClick={() => { onAssign(task.id, m.id); setShowAssign(false); }}
                  >
                    {m.name} ({getRoleLabel(m.role_type, 'zh')})
                  </button>
                ))}
            </div>
          )}
        </div>
      )}

      {/* 角色 Badge */}
      <div className="flex items-center justify-between">
        <RoleTypeBadge
          roleType={task.role_type}
          hasMatchingAgent={matchingAgent}
        />

        {/* 操作按钮 */}
        <div className="flex gap-1">
          {task.status === 'draft' && (
            <>
              <button
                onClick={() => onConfirm(task.id)}
                className="text-xs bg-blue-500 text-white px-2 py-1 rounded hover:bg-blue-600"
              >
                确认发布
              </button>
              <button
                onClick={() => onEdit(task)}
                className="p-1 text-gray-400 hover:text-gray-600 rounded hover:bg-gray-100"
              >
                <Edit2 className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => onDelete(task.id)}
                className="p-1 text-gray-400 hover:text-red-500 rounded hover:bg-red-50"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </>
          )}

          {task.status === 'open' && !task.assignee_agent_id && (
            <button
              onClick={() => setShowAssign(!showAssign)}
              className="p-1 text-gray-400 hover:text-blue-500 rounded hover:bg-blue-50"
              title="手动指派"
            >
              <UserPlus className="w-3.5 h-3.5" />
            </button>
          )}

          {task.status === 'interrupted' && (
            <>
              <button
                onClick={() => onEdit(task)}
                className="text-xs bg-orange-500 text-white px-2 py-1 rounded hover:bg-orange-600"
              >
                编辑并发布
              </button>
              <button
                onClick={() => onDelete(task.id)}
                className="p-1 text-gray-400 hover:text-red-500 rounded hover:bg-red-50"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </>
          )}

          {task.status === 'completed' && (
            <CheckCircle2 className="w-4 h-4 text-green-500" />
          )}
        </div>
      </div>
    </div>
  );
};
