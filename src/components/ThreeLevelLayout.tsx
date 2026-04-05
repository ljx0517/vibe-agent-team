import React, { useEffect, useState } from 'react';
import { motion } from 'framer-motion';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  FolderOpen, FileText, Users, BarChart, MessageSquare, Settings, Network, Cpu,
  Search, Plus, MoreVertical, UserPlus, ChevronDown,
} from 'lucide-react';
import { cn, getRoleLabel } from '@/lib/utils';
import { ScrollArea } from '@/components/ui/scroll-area';
import { Input } from '@/components/ui/input';
import { Loader2 } from 'lucide-react';
import { Avatar } from './Avatar';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { CreateProjectDialog } from '@/components/CreateProjectDialog';
import { Settings as SettingsComponent } from '@/components/Settings';
import { Teammates } from './Teammates';
import { MCPManager } from './MCPManager';
import { api, type Agent } from '@/lib/api';
import { ProjectChatView, type Member, type ProjectInfo } from './ProjectChatView';
import { TaskBoard } from './TaskBoard';
import { ProviderConfigPage } from './ProviderConfigPage';
import { Switch } from '@/components/ui/switch';

// 左侧导航项
interface NavItem {
  id: string;
  label: string;
  icon: React.ReactNode;
}

// 全局导航列表
const globalNavItems: NavItem[] = [
  { id: 'projects', label: '项目', icon: <FolderOpen className="w-5 h-5" /> },
  { id: 'documents', label: '文档', icon: <FileText className="w-5 h-5" /> },
  { id: 'team', label: '成员管理', icon: <Users className="w-5 h-5" /> },
  { id: 'analytics', label: '分析', icon: <BarChart className="w-5 h-5" /> },
  { id: 'messages', label: '消息', icon: <MessageSquare className="w-5 h-5" /> },
  { id: 'mcp', label: 'MCP', icon: <Network className="w-5 h-5" /> },
  { id: 'provider', label: 'Provider', icon: <Cpu className="w-5 h-5" /> },
  { id: 'settings', label: '设置', icon: <Settings className="w-5 h-5" /> },
];

interface SelectedTeamlead {
  id: string;
  name: string;
  nickname?: string;
  gender?: string;
  prompt?: string;
  model?: string;
  color?: string;
}

interface ThreeLevelLayoutProps {
  className?: string;
  onAddClick?: (project: { name: string; projectCode?: string; description: string; workDir: string; teamlead?: SelectedTeamlead; pm?: SelectedTeamlead; gsdtEnabled?: boolean; gsdtAutoStart?: boolean }) => void;
  onPresetAddClick?: (preset: { presetId: string; presetName: string; projectName: string; workDir: string; variant?: string }) => void;
  projects?: ProjectInfo[];
  members?: Member[];
  isCreatingProject?: boolean;
  onCreatingProjectChange?: (isCreating: boolean) => void;
  /** 更新侧边栏项目元数据（如切换 GSDT 后同步 `gsdt_enabled`） */
  onProjectPatch?: (projectId: string, patch: Partial<ProjectInfo>) => void;
  onNotify?: (message: string, type: 'success' | 'error' | 'info') => void;
}

export const ThreeLevelLayout: React.FC<ThreeLevelLayoutProps> = ({
  className,
  onAddClick,
  onPresetAddClick,
  projects = [],
  members: _members = [], // 使用 _members 避免未使用警告，内部使用 projectMembers
  isCreatingProject = false,
  onCreatingProjectChange,
  onProjectPatch,
  onNotify,
}) => {
  const [selectedNav, setSelectedNav] = useState<string>('projects');
  const [selectedProject, setSelectedProject] = useState<ProjectInfo | null>(null);
  const [gsdToggling, setGsdToggling] = useState(false);
  const [currentView, setCurrentView] = useState<'chat' | 'board'>('chat');
  const [projectSearchQuery, setProjectSearchQuery] = useState('');
  const [showCreateDialog, setShowCreateDialog] = useState(false);
  const [projectMembers, setProjectMembers] = useState<Member[]>([]);
  const [showAddMemberModal, setShowAddMemberModal] = useState(false);
  const [availableMembers, setAvailableMembers] = useState<Agent[]>([]);
  const [loadingAvailableMembers, setLoadingAvailableMembers] = useState(false);
  /** 点击某人的「添加」时，弹出 Git 设置弹窗，此处为待添加的 agent */
  const [agentToAddForGit, setAgentToAddForGit] = useState<Agent | null>(null);
  const [gitDialogRepo, setGitDialogRepo] = useState('');
  const [gitDialogBranch, setGitDialogBranch] = useState('');
  const [isAddingOneMember, setIsAddingOneMember] = useState(false);

  // 加载可选成员（排除 teamlead 角色，排除已添加到当前项目的成员）
  const loadAvailableMembers = async () => {
    try {
      setLoadingAvailableMembers(true);
      console.log('[AddMember] Loading agents...');
      const allAgents = await api.listAgents();
      console.log('[AddMember] All agents with role_type:', allAgents.map(a => ({ name: a.name, role_type: a.role_type, id: a.id })));
      console.log('[AddMember] Current project members:', projectMembers.map(m => ({ id: m.id, name: m.name })));

      // 排除已添加到当前项目的成员
      const existingMemberIds = new Set(projectMembers.map(m => m.id));
      console.log('[AddMember] Existing member IDs:', existingMemberIds);

      const filtered = allAgents.filter(agent => {
        if (!agent.id) return false;
        // 排除 teamlead 角色
        if (agent.role_type === 'teamlead') return false;
        // 排除已添加的成员
        if (existingMemberIds.has(agent.id)) return false;
        return true;
      });
      console.log('[AddMember] Filtered agents:', filtered);
      setAvailableMembers(filtered);
    } catch (error) {
      console.error('[AddMember] Failed to load available members:', error);
    } finally {
      setLoadingAvailableMembers(false);
    }
  };

  // 点击添加成员按钮
  const handleAddMemberClick = () => {
    loadAvailableMembers();
    setShowAddMemberModal(true);
  };

  // 点击某人的「添加」→ 打开 Git 设置弹窗
  const openGitDialogForAgent = (agent: Agent) => {
    setAgentToAddForGit(agent);
    setGitDialogRepo('');
    setGitDialogBranch('');
  };

  // 在 Git 设置弹窗中确认添加
  const handleConfirmAddWithGit = async () => {
    if (!selectedProject || !agentToAddForGit?.id) return;
    setIsAddingOneMember(true);
    try {
      await api.addAgentToProject(
        selectedProject.project_id,
        agentToAddForGit.id,
        undefined,
        gitDialogRepo.trim() || undefined,
        gitDialogBranch.trim() || undefined,
      );
      const agents = await api.listProjectAgents(selectedProject.project_id);
      const members: Member[] = agents.map(agent => ({
        id: String(agent.id) || '',
        projectAgentId: agent.project_agent_id || undefined,
        name: agent.nickname || agent.name,
        avatar: agent.icon || undefined,
        color: agent.color ?? undefined,
        role_type: agent.role_type,
        git_repo: agent.git_repo ?? undefined,
        git_branch: agent.git_branch ?? undefined,
        work_dir: agent.work_dir ?? undefined,
      }));
      setProjectMembers(members);
      setAvailableMembers(prev => prev.filter(a => a.id !== agentToAddForGit.id));
      setAgentToAddForGit(null);
      setGitDialogRepo('');
      setGitDialogBranch('');
    } catch (error) {
      console.error('[AddMember] Failed to add member:', error);
    } finally {
      setIsAddingOneMember(false);
    }
  };

  useEffect(() => {
    console.log('current selectedNav', selectedNav);
  }, [selectedNav]);

  // 当选中项目变化时，获取项目成员
  useEffect(() => {
    const fetchProjectMembers = async () => {
      if (selectedProject) {
        try {
          const agents = await invoke<Array<{
            id: string | null;
            name: string;
            icon: string;
            color: string | null;
            nickname: string | null;
            role_type?: string;
            project_agent_id?: string | null;
            git_repo?: string | null;
            git_branch?: string | null;
            work_dir?: string | null;
          }>>('list_project_agents', { projectId: selectedProject.project_id });

          // 转换为 Member 格式
          const members: Member[] = agents.map(agent => ({
            id: agent.id || '',
            projectAgentId: agent.project_agent_id || undefined,
            name: agent.nickname || agent.name,
            avatar: agent.icon || undefined,
            color: agent.color ?? undefined,
            role_type: agent.role_type,
            git_repo: agent.git_repo ?? undefined,
            git_branch: agent.git_branch ?? undefined,
            work_dir: agent.work_dir ?? undefined,
          }));
          setProjectMembers(members);

          // 获取成员进程状态
          try {
            const statuses = await api.getProjectMemberStatuses(selectedProject.project_id);
            // 将状态映射到成员（以 projectAgentId 作为匹配键）
            setProjectMembers(prev => prev.map(member => {
              const statusInfo = statuses.find(s => s.project_agent_id === member.projectAgentId);
              return {
                ...member,
                status: statusInfo?.status as "pending" | "running" | "completed" | "stopped" | "error" | undefined,
              };
            }));
          } catch (statusError) {
            console.error('Failed to fetch member statuses:', statusError);
          }
        } catch (error) {
          console.error('Failed to fetch project members:', error);
          setProjectMembers([]);
        }
      } else {
        setProjectMembers([]);
      }
    };

    fetchProjectMembers();
  }, [selectedProject]);

  // 父级更新 projects（如 gsdt_enabled）后，同步当前选中项，避免开关显示旧值
  useEffect(() => {
    setSelectedProject((prev) => {
      if (!prev) return prev;
      const fresh = projects.find((p) => p.project_id === prev.project_id);
      return fresh ?? prev;
    });
  }, [projects]);

  const handleGsdToggle = async (checked: boolean) => {
    if (!selectedProject || selectedProject.preset_id) return;
    setGsdToggling(true);
    try {
      await api.setProjectGsdtEnabled(selectedProject.project_id, checked);
      onProjectPatch?.(selectedProject.project_id, { gsdt_enabled: checked });
      onNotify?.(
        checked ? '已开启 GSDT；正在向项目目录安装…' : '已关闭 GSDT 流程',
        'success'
      );
    } catch (e: unknown) {
      onNotify?.(e instanceof Error ? e.message : String(e), 'error');
    } finally {
      setGsdToggling(false);
    }
  };

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<{ project_id: string; success: boolean; detail?: string | null }>(
      'gsdt-install-result',
      (e) => {
        const pid = e.payload.project_id;
        if (pid !== selectedProject?.project_id) return;
        if (e.payload.success) {
          onNotify?.('GSDT 已安装到项目目录', 'success');
        } else {
          onNotify?.(
            `GSDT 安装未完成：${e.payload.detail ?? '请查看日志或手动执行 npx gsdt@latest --claude --local'}`,
            'error'
          );
        }
      }
    ).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [selectedProject?.project_id, onNotify]);

  // 监听成员状态更新事件，实时刷新成员状态
  useEffect(() => {
    if (!selectedProject) return;

    const fetchMemberStatuses = async () => {
      try {
        const statuses = await api.getProjectMemberStatuses(selectedProject.project_id);
        // 以 projectAgentId 作为匹配键，对齐后端 project_agents.id 维度
        setProjectMembers(prev => prev.map(member => {
          const statusInfo = statuses.find(s => s.project_agent_id === member.projectAgentId);
          return {
            ...member,
            status: statusInfo?.status as "pending" | "running" | "completed" | "stopped" | "error" | undefined,
          };
        }));
      } catch (statusError) {
        console.error('Failed to fetch member statuses:', statusError);
      }
    };

    let unlisten: (() => void) | undefined;
    const setupListener = async () => {
      unlisten = await listen(`member-status-update:${selectedProject.project_id}`, () => {
        console.log('[ThreeLevelLayout] Member status updated, refreshing...');
        fetchMemberStatuses();
      });
    };

    setupListener();

    return () => {
      if (unlisten) {
        unlisten();
      }
    };
  }, [selectedProject]);


  // 过滤项目
  const filteredProjects = projects.filter(p =>
    p.project_name.toLowerCase().includes(projectSearchQuery.toLowerCase())
  );

  // 处理新建项目
  const handleCreateProject = (project: Parameters<NonNullable<typeof onAddClick>>[0]) => {
    onAddClick?.(project);
    setShowCreateDialog(false);
  };


  // 渲染第一栏 - 全局导航
  const renderGlobalNav = () => (
    <div className="w-14 bg-blue-50/50 flex flex-col items-center py-4 border-r">
      {/* 窗口控制按钮 */}
      {/*<div className="flex gap-1.5 mb-6">*/}
      {/*  <div className="w-3 h-3 rounded-full bg-red-400" />*/}
      {/*  <div className="w-3 h-3 rounded-full bg-yellow-400" />*/}
      {/*  <div className="w-3 h-3 rounded-full bg-green-400" />*/}
      {/*</div>*/}

      {/* 导航图标 */}
      <div className="flex flex-col gap-4 flex-1">
        {globalNavItems.map((item) => (
          <motion.button
            key={item.id}
            whileHover={{ scale: 1.05 }}
            whileTap={{ scale: 0.95 }}
            onClick={() => setSelectedNav(item.id)}
            className={cn(
              "w-10 h-10 rounded-lg flex items-center justify-center transition-colors",
              selectedNav === item.id
                ? "bg-black text-white"
                : "text-gray-500 hover:bg-gray-100"
            )}
            title={item.label}
          >
            {item.icon}
          </motion.button>
        ))}
      </div>
    </div>
  );

  // 渲染第二栏 - 项目列表
  const renderProjectList = () => (
    <div className="w-56 bg-red-50/50 flex flex-col border-r">
      {/* 搜索和添加 */}
      <div className="p-3 border-b">
        <div className="flex gap-2">
          <div className="relative flex-1">
            <Search className="absolute left-2 top-1/2 -translate-y-1/2 w-4 h-4 text-gray-400" />
            <Input
              placeholder="搜索项目"
              value={projectSearchQuery}
              onChange={(e) => setProjectSearchQuery(e.target.value)}
              className="pl-8 h-8 bg-white text-sm"
            />
          </div>
          <motion.button
            whileHover={{ scale: 1.05 }}
            whileTap={{ scale: 0.95 }}
            onClick={() => setShowCreateDialog(true)}
            className="w-8 h-8 bg-red-500 text-white rounded-md flex items-center justify-center"
            title="新建项目"
          >
            <Plus className="w-4 h-4" />
          </motion.button>
        </div>
      </div>

      {/* 项目列表 */}
      <ScrollArea className="flex-1 p-2">
        {filteredProjects.length === 0 ? (
          <div className="text-center py-8 text-gray-400 text-sm">
            <p>暂无项目</p>
            <p className="text-xs mt-1">点击 + 创建新项目</p>
          </div>
        ) : (
          <div className="space-y-2">
            {filteredProjects.map((project) => {
              const isPreset = !!project.preset_id;
              const isSelected = selectedProject?.project_id === project.project_id && !project.initializing;
              return (
              <motion.div
                key={project.project_id}
                whileHover={project.initializing ? {} : { scale: 1.01 }}
                onClick={() => {
                  if (!project.initializing) {
                    setSelectedProject(project);
                    setCurrentView('chat');
                  }
                }}
                className={cn(
                  "p-2 rounded-lg transition-all relative overflow-hidden",
                  project.initializing
                    ? "cursor-not-allowed opacity-50"
                    : "cursor-pointer hover:bg-white/50",
                  project.init_error ? "border border-red-200 bg-red-50/30" : "",
                  isSelected
                    ? isPreset ? "bg-amber-100/80" : "bg-purple-100/80"
                    : ""
                )}
              >
                {isSelected && (
                  <div className={cn("absolute inset-0", isPreset ? "bg-amber-500/10" : "bg-purple-500/10")} />
                )}

                <div className="flex items-center gap-2 relative">
                  <div className={cn(
                    "w-10 h-10 rounded-md flex items-center justify-center text-xs font-medium shrink-0",
                    isPreset
                      ? "bg-gradient-to-br from-amber-400 to-orange-400 text-white text-base"
                      : "bg-gradient-to-br from-purple-300 to-blue-300 text-white"
                  )}>
                    {isPreset ? "🔍" : project.project_name.charAt(0)}
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="font-medium text-sm truncate">{project.project_name}</span>
                      {isPreset && (
                        <span className="shrink-0 inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-medium bg-amber-100 text-amber-700 border border-amber-200">
                          评审
                        </span>
                      )}
                    </div>
                    <div className="text-xs text-gray-400 truncate">{project.workspace_path}</div>
                    {project.init_error && (
                      <p className="text-xs text-red-600 mt-1 line-clamp-3" title={project.init_error}>
                        {project.init_error}
                      </p>
                    )}
                    {/* 进度条 */}
                    {project.initializing && project.progress && (
                      <div className="mt-1">
                        <div className="flex items-center justify-between text-xs text-blue-500 mb-0.5">
                          <span>{project.progress.message}</span>
                        </div>
                        <div className="h-1 bg-gray-200 rounded-full overflow-hidden">
                          <div
                            className="h-full bg-blue-500 transition-all duration-300"
                            style={{
                              width: project.progress.step === 'starting' ? '5%' :
                                     project.progress.step === 'preparing' ? '10%' :
                                     project.progress.step === 'writing_skill' ? '15%' :
                                     project.progress.step === 'finding_claude' ? '20%' :
                                     project.progress.step === 'executing_claude' ? '40%' :
                                     project.progress.step === 'parsing_json' ? '60%' :
                                     project.progress.step === 'installing_gsd' ? '75%' :
                                     project.progress.step === 'saving_agents' ? '90%' :
                                     project.progress.step === 'completed' ? '100%' : '30%'
                            }}
                          />
                        </div>
                      </div>
                    )}
                  </div>
                  {/* Loading 图标 */}
                  {project.initializing && (
                    <Loader2 className="w-4 h-4 animate-spin text-blue-500" />
                  )}
                </div>
              </motion.div>
              );
            })}
          </div>
        )}
      </ScrollArea>
    </div>
  );

  // 渲染第三栏 - 主内容区
  const renderMainContent = () => (
    <div className="flex-1 bg-white flex flex-col overflow-hidden">
      {selectedProject ? (
        <>
          {/* 项目聊天窗口顶部标题栏 */}
          <div className="h-14 border-b flex items-center justify-between px-4">
            <div className="flex items-center gap-3">
              {/* 视图切换下拉（预置项目如评审组只有聊天，不显示切换） */}
              {selectedProject.preset_id ? (
                <span className="text-sm font-medium text-gray-700 bg-gray-100 rounded-md px-3 py-1.5">💬 聊天</span>
              ) : (
                <div className="relative">
                  <select
                    value={currentView}
                    onChange={(e) => setCurrentView(e.target.value as 'chat' | 'board')}
                    className="appearance-none bg-gray-100 hover:bg-gray-200 text-sm font-medium text-gray-700 rounded-md px-3 py-1.5 pr-7 cursor-pointer border-0 outline-none focus:ring-2 focus:ring-blue-400 transition-colors"
                  >
                    <option value="chat">💬 聊天</option>
                    <option value="board">📋 任务看板</option>
                  </select>
                  <ChevronDown className="absolute right-2 top-1/2 -translate-y-1/2 w-3.5 h-3.5 text-gray-500 pointer-events-none" />
                </div>
              )}
              <div>
                <h1 className="text-lg font-semibold">{selectedProject.project_name}</h1>
              </div>
              {!selectedProject.preset_id && (
                <div
                  className="flex items-center gap-2 ml-2 pl-3 border-l border-gray-200"
                  title="关闭后不再注入 GSDT 路由与提示；开启后会向项目工作目录安装 GSDT"
                >
                  <span className="text-xs text-gray-500 whitespace-nowrap">GSDT</span>
                  <Switch
                    checked={!!selectedProject.gsdt_enabled}
                    disabled={gsdToggling || !!selectedProject.initializing}
                    onCheckedChange={handleGsdToggle}
                  />
                </div>
              )}
            </div>
            <div className="flex items-center gap-2">
              <motion.button
                whileHover={{ scale: 1.05 }}
                whileTap={{ scale: 0.95 }}
                className="w-8 h-8 rounded-md hover:bg-gray-100 flex items-center justify-center gap-1"
              >
                <UserPlus className="w-4 h-4 text-gray-500" />
              </motion.button>
              <motion.button
                whileHover={{ scale: 1.05 }}
                whileTap={{ scale: 0.95 }}
                className="w-8 h-8 rounded-md hover:bg-gray-100 flex items-center justify-center"
              >
                <MoreVertical className="w-4 h-4 text-gray-500" />
              </motion.button>
            </div>
          </div>

          {/* 主内容区：条件渲染聊天或看板 */}
          {currentView === 'chat' ? (
            <ProjectChatView
              projectId={selectedProject.project_id}
              projectName={selectedProject.project_name}
              projectMembers={projectMembers}
              selectedProject={selectedProject}
            />
          ) : (
            <TaskBoard
              projectId={selectedProject.project_id}
              projectMembers={projectMembers.map(m => ({
                id: m.id,
                name: m.name,
                role_type: m.role_type,
                avatar: m.avatar,
              }))}
              onSwitchToChat={() => setCurrentView('chat')}
            />
          )}
        </>
      ) : (
        <div className="flex-1 flex items-center justify-center text-gray-300">
          <div className="text-center">
            <FolderOpen className="w-16 h-16 mx-auto mb-4 opacity-50" />
            <p className="text-lg">选择一个项目开始</p>
          </div>
        </div>
      )}
    </div>
  );

  // 渲染第四栏 - 成员列表
  const renderMemberList = () => (
    <div className="w-76 bg-green-50/50 flex flex-col border-l">
      {/* 右侧群成员顶部标题 */}
      <div className="h-14 border-b flex items-center justify-between px-4">
        <span className="text-sm font-medium">群成员 · {projectMembers.length}</span>
        <div className="flex items-center gap-1">
          <motion.button whileHover={{ scale: 1.1 }} className="w-7 h-7 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
            <Search className="w-3.5 h-3.5" />
          </motion.button>
          <motion.button whileHover={{ scale: 1.1 }}
                         title="添加成员"
                         onClick={handleAddMemberClick}
                         className="w-7 h-7 rounded flex items-center justify-center text-gray-400 hover:bg-gray-100">
            <Plus className="w-3.5 h-3.5" />
          </motion.button>
        </div>
      </div>

      {/* 成员列表 - teamlead 排在第一位 */}
      <ScrollArea className="flex-1 p-3">
        {projectMembers.length > 0 ? (
          <div className="space-y-2">
            {([...projectMembers].sort((a, b) => {
              if (a.role_type === 'teamlead' && b.role_type !== 'teamlead') return -1;
              if (a.role_type !== 'teamlead' && b.role_type === 'teamlead') return 1;
              return 0;
            })).map((member) => (
              <div key={member.id} className="flex items-center gap-3 p-2 rounded-lg hover:bg-white/50 cursor-pointer">
                {/* 头像：统一使用 Avatar 组件 */}
                <Avatar avatar={member.avatar} name={member.name} variant="agent" backgroundColor={member.color} />
                <span className="text-sm flex-1">{member.name}</span>
                {/* 进程状态指示点 */}
                <div
                  className={cn(
                    "w-2 h-2 rounded-full flex-shrink-0",
                    member.status === 'running' ? "bg-green-500" :
                    member.status === 'pending' ? "bg-yellow-500" :
                    member.status === 'completed' ? "bg-blue-500" :
                    member.status === 'error' ? "bg-red-500" :
                    "bg-gray-400"
                  )}
                  title={
                    member.status === 'running' ? "运行中" :
                    member.status === 'pending' ? "等待中" :
                    member.status === 'completed' ? "已完成" :
                    member.status === 'error' ? "错误" :
                    "未启动"
                  }
                />
                {member.role_type && member.role_type !== 'teammate' && (
                  <span className={cn(
                    "text-xs px-1.5 py-0.5 rounded",
                    member.role_type === 'teamlead' ? "bg-amber-100 text-amber-700" :
                    member.role_type === 'pm' ? "bg-blue-100 text-blue-700" :
                    member.role_type === 'review_lead' ? "bg-purple-100 text-purple-700" :
                    member.role_type === 'qa' ? "bg-green-100 text-green-700" :
                    member.role_type === 'tech-architect' ? "bg-cyan-100 text-cyan-700" :
                    member.role_type === 'ux-expert' ? "bg-pink-100 text-pink-700" :
                    member.role_type === 'risk-analyst' ? "bg-red-100 text-red-700" :
                    member.role_type === 'business-analyst' ? "bg-orange-100 text-orange-700" :
                    member.role_type === 'market-researcher' ? "bg-teal-100 text-teal-700" :
                    member.role_type === 'devils-advocate' ? "bg-slate-100 text-slate-700" :
                    member.role_type === 'frontend' ? "bg-violet-100 text-violet-700" :
                    member.role_type === 'backend' ? "bg-indigo-100 text-indigo-700" :
                    member.role_type === 'mobile' ? "bg-rose-100 text-rose-700" :
                    member.role_type === 'uiux' ? "bg-fuchsia-100 text-fuchsia-700" :
                    "bg-gray-100 text-gray-700"
                  )}>
                    {member.role_type === 'teamlead' ? 'Lead' :
                     member.role_type === 'pm' ? 'PM' :
                     member.role_type === 'review_lead' ? 'Review' :
                     member.role_type === 'qa' ? 'QA' :
                     member.role_type === 'tech-architect' ? '架构师' :
                     member.role_type === 'ux-expert' ? 'UX' :
                     member.role_type === 'risk-analyst' ? '风险' :
                     member.role_type === 'business-analyst' ? '商业' :
                     member.role_type === 'market-researcher' ? '市场' :
                     member.role_type === 'devils-advocate' ? '魔鬼' :
                     member.role_type === 'frontend' ? '前端' :
                     member.role_type === 'backend' ? '后端' :
                     member.role_type === 'mobile' ? '移动' :
                     member.role_type === 'uiux' ? 'UI/UX' :
                     member.role_type}
                  </span>
                )}
              </div>
            ))}
          </div>
        ) : (
          <div className="text-center py-8 text-gray-400">
            <Users className="w-12 h-12 mx-auto mb-2 opacity-50" />
            <p className="text-sm">项目成员列表</p>
          </div>
        )}
      </ScrollArea>
    </div>
  );

  // 添加成员 Modal（人员列表，每人右侧「添加」按钮）
  const renderAddMemberModal = () => (
    <Dialog open={showAddMemberModal} onOpenChange={setShowAddMemberModal}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>添加项目成员</DialogTitle>
          <DialogDescription>
            点击成员右侧「添加」按钮，在弹窗中配置 Git 信息后即可加入项目（不包括 Team Lead）。
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[320px] overflow-y-auto py-2">
          {loadingAvailableMembers ? (
            <div className="flex items-center justify-center py-8">
              <Loader2 className="w-6 h-6 animate-spin text-muted-foreground" />
            </div>
          ) : availableMembers.length === 0 ? (
            <div className="text-center py-8 text-muted-foreground">
              <Users className="w-12 h-12 mx-auto mb-2 opacity-50" />
              <p>暂无可添加的成员</p>
              <p className="text-xs mt-1">所有成员已加入或无可用成员</p>
            </div>
          ) : (
            <div className="space-y-2">
              {availableMembers.map((agent) => (
                <div
                  key={agent.id}
                  className="flex items-center gap-3 p-3 rounded-lg hover:bg-accent/50 transition-colors"
                >
                  <div className="w-10 h-10 bg-gradient-to-br from-green-300 to-blue-300 rounded-full flex items-center justify-center text-white text-sm font-medium shrink-0">
                    {agent.name.charAt(0)}
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="font-medium text-sm truncate">{agent.name}</div>
                    <div className="text-xs text-muted-foreground">
                      {getRoleLabel(agent.role_type)}
                    </div>
                  </div>
                  <Button
                    size="sm"
                    variant="default"
                    onClick={() => openGitDialogForAgent(agent)}
                  >
                    添加
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={() => setShowAddMemberModal(false)}>
            关闭
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );

  // 设置 Git 信息弹窗（点击某人的「添加」后弹出）
  const renderGitConfigDialog = () => (
    <Dialog
      open={!!agentToAddForGit}
      onOpenChange={(open) => {
        if (!open) {
          setAgentToAddForGit(null);
          setGitDialogRepo('');
          setGitDialogBranch('');
        }
      }}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>设置 Git 信息</DialogTitle>
          <DialogDescription>
            {agentToAddForGit
              ? `为「${agentToAddForGit.nickname || agentToAddForGit.name}」配置在此项目中使用的 Git 仓库与分支（可选，留空亦可添加）`
              : ''}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-4 py-2">
          <div className="space-y-2">
            <label className="text-sm font-medium text-muted-foreground">Git 仓库地址（可选）</label>
            <Input
              placeholder="https://github.com/org/repo.git"
              value={gitDialogRepo}
              onChange={(e) => setGitDialogRepo(e.target.value)}
              className="font-mono text-sm"
            />
          </div>
          <div className="space-y-2">
            <label className="text-sm font-medium text-muted-foreground">Git 分支（可选）</label>
            <Input
              placeholder="main"
              value={gitDialogBranch}
              onChange={(e) => setGitDialogBranch(e.target.value)}
              className="font-mono text-sm"
            />
          </div>
        </div>
        <DialogFooter>
          <Button
            variant="outline"
            onClick={() => {
              setAgentToAddForGit(null);
              setGitDialogRepo('');
              setGitDialogBranch('');
            }}
          >
            取消
          </Button>
          <Button onClick={handleConfirmAddWithGit} disabled={isAddingOneMember}>
            {isAddingOneMember ? (
              <Loader2 className="w-4 h-4 animate-spin mr-2" />
            ) : null}
            确定添加
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );

  // 渲染设置页面 - 使用 SettingsComponent 内部的 Tabs 作为二级导航
  const renderSettingsPage = () => (
    <div className="flex-1 bg-white overflow-hidden">
      <SettingsComponent
        onBack={() => setSelectedNav('projects')}
      />
    </div>
  );

  // 渲染成员管理页面 - 使用 Teammates 组件
  const renderTeamPage = () => (
    <div className="flex-1 bg-white overflow-hidden">
      <Teammates
        onBack={() => setSelectedNav('projects')}
        className="h-full"
      />
    </div>
  );

  // 渲染 MCP Servers 页面 - Manage Model Context Protocol servers
  const renderMCPPage = () => (
    <div className="flex-1 bg-white overflow-hidden">
      <MCPManager onBack={() => setSelectedNav('projects')} />
    </div>
  );

  const renderProviderPage = () => (
    <div className="flex-1 bg-white overflow-hidden">
      <ProviderConfigPage onBack={() => setSelectedNav('projects')} className="h-full" />
    </div>
  );

  // 渲染项目页面 - 二级布局
  const renderProjectPage = () => (
    <>
      {/* 项目页面 - 二级导航（项目列表） */}
      {renderProjectList()}

      {/* 项目页面 - 二级主体 */}
      {renderMainContent()}

      {/* 项目页面 - 第四栏（成员列表） */}
      {selectedProject && renderMemberList()}
    </>
  );

  return (
    <>
      <CreateProjectDialog
        isOpen={showCreateDialog}
        onClose={() => setShowCreateDialog(false)}
        onConfirm={handleCreateProject}
        onPresetConfirm={(preset) => {
          onPresetAddClick?.(preset);
          setShowCreateDialog(false);
        }}
        isLoading={isCreatingProject}
        onLoadingChange={onCreatingProjectChange}
      />
      {renderAddMemberModal()}
      {renderGitConfigDialog()}
      <div className={cn("flex h-full", className)}>
        {/* 第一栏：全局导航 */}
        {renderGlobalNav()}

        {/* 主体部分：根据选中的全局导航项显示对应页面 */}
        {selectedNav === 'settings' ? (
          renderSettingsPage()
        ) : selectedNav === 'team' ? (
          renderTeamPage()
        ) : selectedNav === 'mcp' ? (
          renderMCPPage()
        ) : selectedNav === 'provider' ? (
          renderProviderPage()
        ) : (
          renderProjectPage()
        )}
      </div>
    </>
  );
};
