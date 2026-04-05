import { useState, useEffect, useCallback } from "react";
import { motion } from "framer-motion";
import { Bot, FolderCode, Layout } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, type Project, type Session, type ClaudeMdFile } from "@/lib/api";
import { initializeWebMode } from "@/lib/apiAdapter";
import { TabProvider } from "@/contexts/TabContext";
import { ThemeProvider } from "@/contexts/ThemeContext";
import { Card } from "@/components/ui/card";
import { ProjectList } from "@/components/ProjectList";
import { FilePicker } from "@/components/FilePicker";
import { SessionList } from "@/components/SessionList";
import { CustomTitlebar, SettingsTabId } from "@/components/CustomTitlebar";
import { MarkdownEditor } from "@/components/MarkdownEditor";
import { ClaudeFileEditor } from "@/components/ClaudeFileEditor";
import { Settings } from "@/components/Settings";
import { CCAgents } from "@/components/CCAgents";
import { UsageDashboard } from "@/components/UsageDashboard";
import { MCPManager } from "@/components/MCPManager";
import { NFOCredits } from "@/components/NFOCredits";
import { ThreeLevelLayout } from "@/components/ThreeLevelLayout";
import { ClaudeBinaryDialog } from "@/components/ClaudeBinaryDialog";
import { Toast, ToastContainer } from "@/components/ui/toast";
import { TooltipProvider } from "@/components/ui/tooltip-modern";
import { ProjectSettings } from '@/components/ProjectSettings';
import { TabManager } from "@/components/TabManager";
import { TabContent } from "@/components/TabContent";
import { useTabState } from "@/hooks/useTabState";
import { useAppLifecycle, useTrackEvent } from "@/hooks";
import { StartupIntro } from "@/components/StartupIntro";
import { useGsdtSessionResume } from "@/components/GsdtSessionResumeDialog";

type View =
  | "welcome"
  | "projects"
  | "editor"
  | "claude-file-editor"
  | "settings"
  | "cc-agents"
  | "create-agent"
  | "github-agents"
  | "agent-execution"
  | "agent-run-view"
  | "mcp"
  | "usage-dashboard"
  | "project-settings"
  | "tabs" // New view for tab-based interface
  | "three-level"; // Three-level menu layout

/**
 * AppContent component - Contains the main app logic, wrapped by providers
 */
// 数据库项目类型
interface DbProject {
  project_id: string;
  project_name: string;
  project_code?: string;
  description?: string;
  workspace_id: string;
  workspace_path: string;
  initializing?: boolean;
  preset_id?: string | null;
  /** 与 DB `gsdt_enabled` 一致 */
  gsdt_enabled?: boolean;
  /** 后台创建群成员失败时的错误（成功为 undefined） */
  init_error?: string | null;
  progress?: {
    step: string;
    message: string;
  } | null;
}

function AppContent() {
  const [view, setView] = useState<View>("three-level"); /*tabs*/
  const { createClaudeMdTab, createSettingsTab, createUsageTab, createMCPTab, createAgentsTab, createTeammatesTab } = useTabState();
  const [projects, setProjects] = useState<Project[]>([]);
  const [dbProjects, setDbProjects] = useState<DbProject[]>([]);
  const [selectedProject, setSelectedProject] = useState<Project | null>(null);

  // GSDT 会话恢复
  const {
    ResumeDialog: GsdResumeDialog,
  } = useGsdtSessionResume((session) => {
    // 恢复 GSDT 会话：切换到对应项目
    console.log('[GSDT Resume] Restoring session:', session);
    // 找到对应的项目并选中
    const project = dbProjects.find(p => p.project_id === session.project_id);
    if (project) {
      // 构造兼容的类型
      const projectForSelection: Project = {
        id: project.project_id,
        path: project.workspace_path,
        sessions: [],
        created_at: Date.now(),
      };
      setSelectedProject(projectForSelection);
    }
  });
  const [sessions, setSessions] = useState<Session[]>([]);
  const [editingClaudeFile, setEditingClaudeFile] = useState<ClaudeMdFile | null>(null);
  const [loading, setLoading] = useState(true);
  const [isCreatingProject, setIsCreatingProject] = useState(false);
  const [_error, setError] = useState<string | null>(null);
  const [showNFO, setShowNFO] = useState(false);
  const [showClaudeBinaryDialog, setShowClaudeBinaryDialog] = useState(false);
  const [showProjectPicker, setShowProjectPicker] = useState(false);
  const [homeDirectory, setHomeDirectory] = useState<string>('/');
  const [toast, setToast] = useState<{ message: string; type: "success" | "error" | "info" } | null>(null);
  const [projectForSettings, setProjectForSettings] = useState<Project | null>(null);
  const [previousView] = useState<View>("welcome");

  const patchDbProject = useCallback((projectId: string, patch: Partial<DbProject>) => {
    setDbProjects((prev) =>
      prev.map((p) => (p.project_id === projectId ? { ...p, ...patch } : p))
    );
  }, []);

  const notifyFromLayout = useCallback((message: string, type: "success" | "error" | "info") => {
    setToast({ message, type });
  }, []);
  
  // Initialize analytics lifecycle tracking
  useAppLifecycle();
  const trackEvent = useTrackEvent();
  
  // Track user journey milestones
  const [hasTrackedFirstChat] = useState(false);
  // const [hasTrackedFirstAgent] = useState(false);
  
  // Track when user reaches different journey stages
  useEffect(() => {
    if (view === "projects" && projects.length > 0 && !hasTrackedFirstChat) {
      // User has projects - they're past onboarding
      trackEvent.journeyMilestone({
        journey_stage: 'onboarding',
        milestone_reached: 'projects_created',
        time_to_milestone_ms: Date.now() - performance.timing.navigationStart
      });
    }
  }, [view, projects.length, hasTrackedFirstChat, trackEvent]);

  // Initialize web mode compatibility on mount
  useEffect(() => {
    initializeWebMode();
  }, []);

  // Load projects on mount when in projects view
  useEffect(() => {
    if (view === "projects") {
      loadProjects();
    } else if (view === "welcome") {
      // Reset loading state for welcome view
      setLoading(false);
    }
  }, [view]);

  // Load database projects when view is three-level
  useEffect(() => {
    if (view === "three-level") {
      const loadDbProjects = async () => {
        try {
          const result = await invoke<DbProject[]>("storage_list_projects");
          setDbProjects(result);
        } catch (error) {
          console.error("加载项目列表失败:", error);
        }
      };
      loadDbProjects();
    }
  }, [view]);

  // Listen for project-initialized event from backend
  useEffect(() => {
    if (view !== "three-level") return;

    const unlistenInitialized = listen<string>("project-initialized", async (event) => {
      console.log("Project initialized event received:", event.payload);
      // Refresh project list when a project finishes initialization
      try {
        const result = await invoke<DbProject[]>("storage_list_projects");
        // 保留本地正在进行的项目状态，只更新已完成的项目
        setDbProjects(prev => {
          const localInProgress = prev.filter(p => p.initializing && p.progress && !p.progress.message.includes('完成'));
          const serverProjects = result.map(p => {
            // 如果服务器上的项目已完成（initializing = 0），但本地还在进行中，标记为完成
            if (!p.initializing && localInProgress.some(l => l.project_id === p.project_id)) {
              return { ...p, initializing: false };
            }
            return p;
          });
          // 合并：保留本地正在进行的项目，其他用服务器数据
          return [...localInProgress, ...serverProjects.filter(s => !localInProgress.some(l => l.project_id === s.project_id))];
        });
      } catch (error) {
        console.error("刷新项目列表失败:", error);
      }
    });

    // Listen for project-progress event from backend
    const unlistenProgress = listen<{project_id: string; step: string; message: string}>("project-progress", (event) => {
      const { project_id, step, message } = event.payload;
      // Update project progress in the list
      setDbProjects(prev => prev.map(p => {
        if (p.project_id === project_id) {
          return { ...p, progress: { step, message } };
        }
        return p;
      }));
    });

    const unlistenInitFailed = listen<{ project_id: string; error: string }>(
      "project-initialization-failed",
      (event) => {
        const { project_id, error } = event.payload;
        setToast({
          message: `群成员初始化失败：${error}`,
          type: "error",
        });
        setDbProjects((prev) =>
          prev.map((p) =>
            p.project_id === project_id
              ? {
                  ...p,
                  initializing: false,
                  init_error: error,
                  progress: { step: "failed", message: `创建失败：${error}` },
                }
              : p
          )
        );
      }
    );

    const handleGsdtAutoStart = async (
      event: { payload: { project_id: string; description: string; project_name: string } }
    ) => {
      const { project_id, description, project_name } = event.payload;
      console.log("[GSDT-AUTO] Received auto-start:", project_id, project_name);
      try {
        const gsdPrompt = description?.trim()
          ? `请自动开始 GSDT 流程。项目名称：${project_name}。用户的 idea 如下：\n\n${description}\n\n请在项目工作目录中执行 /gsdt:new-project --auto 命令来初始化项目规划。不需要询问用户任何问题，直接根据上述 idea 进行自动化 research 和规划。`
          : `请自动开始 GSDT 流程。项目名称：${project_name}。请在项目工作目录中执行 /gsdt:new-project --auto 命令来初始化项目规划。`;
        await api.sendMessage(project_id, gsdPrompt, "system", "System");
        console.log("[GSDT-AUTO] Auto-start message sent successfully");
      } catch (error) {
        console.error("[GSDT-AUTO] Failed to send auto-start message:", error);
      }
    };
    const unlistenGsdtAutoStart = listen<{project_id: string; description: string; project_name: string}>(
      "gsdt-auto-start",
      handleGsdtAutoStart
    );

    return () => {
      unlistenInitialized.then(fn => fn());
      unlistenProgress.then(fn => fn());
      unlistenInitFailed.then(fn => fn());
      unlistenGsdtAutoStart.then(fn => fn());
    };
  }, [view]);

  // Keyboard shortcuts for tab navigation
  useEffect(() => {
    if (view !== "tabs") return;
    
    const handleKeyDown = (e: KeyboardEvent) => {
      const isMac = navigator.platform.toUpperCase().indexOf('MAC') >= 0;
      const modKey = isMac ? e.metaKey : e.ctrlKey;
      
      if (modKey) {
        switch (e.key) {
          case 't':
            e.preventDefault();
            window.dispatchEvent(new CustomEvent('create-chat-tab'));
            break;
          case 'w':
            e.preventDefault();
            window.dispatchEvent(new CustomEvent('close-current-tab'));
            break;
          case 'Tab':
            e.preventDefault();
            if (e.shiftKey) {
              window.dispatchEvent(new CustomEvent('switch-to-previous-tab'));
            } else {
              window.dispatchEvent(new CustomEvent('switch-to-next-tab'));
            }
            break;
          default:
            // Handle number keys 1-9
            if (e.key >= '1' && e.key <= '9') {
              e.preventDefault();
              const index = parseInt(e.key) - 1;
              window.dispatchEvent(new CustomEvent('switch-to-tab-by-index', { detail: { index } }));
            }
            break;
        }
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [view]);

  // Listen for Claude not found events
  useEffect(() => {
    const handleClaudeNotFound = () => {
      setShowClaudeBinaryDialog(true);
    };

    window.addEventListener('claude-not-found', handleClaudeNotFound as EventListener);
    return () => {
      window.removeEventListener('claude-not-found', handleClaudeNotFound as EventListener);
    };
  }, []);

  /**
   * Loads all projects from the ~/.claude/projects directory
   */
  const loadProjects = async () => {
    try {
      setLoading(true);
      setError(null);
      const projectList = await api.listProjects();
      setProjects(projectList);
    } catch (err) {
      console.error("Failed to load projects:", err);
      setError("Failed to load projects. Please ensure ~/.claude directory exists.");
    } finally {
      setLoading(false);
    }
  };

  /**
   * Handles project selection and loads its sessions
   */
  const handleProjectClick = async (project: Project) => {
    try {
      setLoading(true);
      setError(null);
      const sessionList = await api.getProjectSessions(project.id);
      setSessions(sessionList);
      setSelectedProject(project);
    } catch (err) {
      console.error("Failed to load sessions:", err);
      setError("Failed to load sessions for this project.");
    } finally {
      setLoading(false);
    }
  };

  /**
   * Opens the project directory picker
   */
  const handleOpenProject = async () => {
    // Get home directory before showing picker
    const homeDir = await api.getHomeDirectory();
    setHomeDirectory(homeDir);
    setShowProjectPicker(true);
  };

  /**
   * Opens a new Claude Code session in the interactive UI
   */
  // New session creation is handled by the tab system via titlebar actions

  /**
   * Handles editing a CLAUDE.md file from a project
   */
  const handleEditClaudeFile = (file: ClaudeMdFile) => {
    setEditingClaudeFile(file);
    handleViewChange("claude-file-editor");
  };

  /**
   * Returns from CLAUDE.md file editor to projects view
   */
  const handleBackFromClaudeFileEditor = () => {
    setEditingClaudeFile(null);
    handleViewChange("projects");
  };

  /**
   * Handles view changes with navigation protection
   */
  const handleViewChange = (newView: View) => {
    // No need for navigation protection with tabs since sessions stay open
    setView(newView);
  };

  /**
   * Handles navigating to hooks configuration
   */
  // Project settings navigation handled via `projectForSettings` state when needed


  const renderContent = () => {
    switch (view) {
      case "welcome":
        return (
          <div className="flex items-center justify-center p-4" style={{ height: "100%" }}>
            <div className="w-full max-w-4xl">
              {/* Welcome Header */}
              <motion.div
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.15 }}
                className="mb-12 text-center"
              >
                <h1 className="text-4xl font-bold tracking-tight">
                  <span className="rotating-symbol"></span>
                  Welcome to Vibe Agent Team
                </h1>
              </motion.div>

              {/* Navigation Cards */}
              <div className="grid grid-cols-1 md:grid-cols-2 gap-6 max-w-2xl mx-auto">
                {/* CC Agents Card */}
                <motion.div
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.15, delay: 0.05 }}
                >
                  <Card 
                    className="h-64 cursor-pointer transition-all duration-200 hover:scale-105 hover:shadow-lg border border-border/50 shimmer-hover trailing-border"
                    onClick={() => handleViewChange("cc-agents")}
                  >
                    <div className="h-full flex flex-col items-center justify-center p-8">
                      <Bot className="h-16 w-16 mb-4 text-primary" />
                      <h2 className="text-xl font-semibold">CC Agents</h2>
                    </div>
                  </Card>
                </motion.div>

                {/* Projects Card */}
                <motion.div
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.15, delay: 0.1 }}
                >
                  <Card
                    className="h-64 cursor-pointer transition-all duration-200 hover:scale-105 hover:shadow-lg border border-border/50 shimmer-hover trailing-border"
                    onClick={() => handleViewChange("projects")}
                  >
                    <div className="h-full flex flex-col items-center justify-center p-8">
                      <FolderCode className="h-16 w-16 mb-4 text-primary" />
                      <h2 className="text-xl font-semibold">Projects</h2>
                    </div>
                  </Card>
                </motion.div>

                {/* Three Level Layout Card */}
                <motion.div
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.15, delay: 0.15 }}
                >
                  <Card
                    className="h-64 cursor-pointer transition-all duration-200 hover:scale-105 hover:shadow-lg border border-border/50 shimmer-hover trailing-border"
                    onClick={() => handleViewChange("three-level")}
                  >
                    <div className="h-full flex flex-col items-center justify-center p-8">
                      <Layout className="h-16 w-16 mb-4 text-primary" />
                      <h2 className="text-xl font-semibold">三级布局</h2>
                    </div>
                  </Card>
                </motion.div>

              </div>
            </div>
          </div>
        );

      case "cc-agents":
        return (
          <CCAgents 
            onBack={() => handleViewChange("welcome")} 
          />
        );

      case "editor":
        return (
          <div className="flex-1 overflow-hidden">
            <MarkdownEditor onBack={() => handleViewChange("welcome")} />
          </div>
        );
      
      case "settings":
        return <Settings onBack={() => handleViewChange("welcome")} />;
      
      case "projects":
        if (selectedProject) {
          return (
            <SessionList
              sessions={sessions}
              projectPath={selectedProject.path}
              onEditClaudeFile={handleEditClaudeFile}
            />
          );
        }
        return (
          <ProjectList
            projects={projects}
            onProjectClick={handleProjectClick}
            onOpenProject={handleOpenProject}
            loading={loading}
          />
        );
      
      case "claude-file-editor":
        return editingClaudeFile ? (
          <ClaudeFileEditor
            file={editingClaudeFile}
            onBack={handleBackFromClaudeFileEditor}
          />
        ) : null;
      
      case "tabs":
        return (
          <div className="h-full flex flex-col">
            <TabManager className="flex-shrink-0" />
            <div className="flex-1 overflow-hidden">
              <TabContent />
            </div>
          </div>
        );
      
      case "usage-dashboard":
        return (
          <UsageDashboard onBack={() => handleViewChange("welcome")} />
        );
      
      case "mcp":
        return (
          <MCPManager onBack={() => handleViewChange("welcome")} />
        );
      
      case "project-settings":
        if (projectForSettings) {
          return (
            <ProjectSettings
              project={projectForSettings}
              onBack={() => {
                setProjectForSettings(null);
                handleViewChange(previousView || "projects");
              }}
            />
          );
        }
        break;

      case "three-level":
        return (
          <ThreeLevelLayout
            projects={dbProjects}
            members={[]}
            isCreatingProject={isCreatingProject}
            onCreatingProjectChange={setIsCreatingProject}
            onProjectPatch={patchDbProject}
            onNotify={notifyFromLayout}
            onAddClick={async (project) => {
              console.log("新建项目:", project);
              try {
                const result = await invoke<{ project_id: string; workspace_id: string }>(
                  "storage_create_project",
                  {
                    input: {
                      name: project.name,
                      project_code: undefined,
                      description: project.description,
                      work_dir: project.workDir,
                      teamlead: project.teamlead ? {
                        id: project.teamlead.id,
                        name: project.teamlead.name,
                        nickname: project.teamlead.nickname,
                        gender: project.teamlead.gender,
                        prompt: project.teamlead.prompt,
                        model: project.teamlead.model,
                        color: project.teamlead.color,
                      } : undefined,
                      pm: project.pm ? {
                        id: project.pm.id,
                        name: project.pm.name,
                        nickname: project.pm.nickname,
                        gender: project.pm.gender,
                        prompt: project.pm.prompt,
                        model: project.pm.model,
                        color: project.pm.color,
                      } : undefined,
                      gsdt_enabled: project.gsdtEnabled ?? false,
                      gsdt_auto_start: project.gsdtAutoStart ?? false,
                    },
                  }
                ).catch(err => {
                  console.error("创建项目失败:", err);
                  throw err;
                });
                console.log("项目创建成功:", result);

                const newProject: DbProject = {
                  project_id: result.project_id,
                  project_name: project.name,
                  workspace_id: result.workspace_id,
                  workspace_path: project.workDir,
                  initializing: true,
                  gsdt_enabled: project.gsdtEnabled ?? false,
                  progress: { step: 'starting', message: '启动后台任务...' }
                };
                setDbProjects(prev => [newProject, ...prev]);
                setIsCreatingProject(false);

                setToast({
                  message: `项目已添加，正在后台创建群成员…`,
                  type: "info"
                });
              } catch (error: any) {
                console.error("创建项目失败:", error);
                setIsCreatingProject(false);
                setToast({
                  message: `创建项目失败: ${error?.toString() || "未知错误"}`,
                  type: "error"
                });
              }
            }}
            onPresetAddClick={async (preset) => {
              console.log("创建预置项目:", preset);
              try {
                const result = await invoke<{ project_id: string; workspace_id: string }>(
                  "storage_create_preset_project",
                  {
                    presetId: preset.presetId,
                    projectName: preset.projectName,
                    workDir: preset.workDir,
                    variant: preset.variant || null,
                  }
                );
                console.log("预置项目创建成功:", result);

                const newProject: DbProject = {
                  project_id: result.project_id,
                  project_name: preset.projectName,
                  workspace_id: result.workspace_id,
                  workspace_path: preset.workDir,
                  initializing: false,
                  preset_id: preset.presetId,
                  gsdt_enabled: false,
                };
                setDbProjects(prev => [newProject, ...prev]);
                setIsCreatingProject(false);

                setToast({
                  message: "预置项目创建成功！",
                  type: "success"
                });
              } catch (error: any) {
                console.error("创建预置项目失败:", error);
                setIsCreatingProject(false);
                setToast({
                  message: `创建预置项目失败: ${error?.toString() || "未知错误"}`,
                  type: "error"
                });
              }
            }}
          />
        );
      
      default:
        return null;
    }
  };

  return (
    <div className="h-screen flex flex-col">
      {/* Custom Titlebar */}
      <CustomTitlebar
        onAgentsClick={() => createAgentsTab()}
        onTeammatesClick={() => createTeammatesTab()}
        onUsageClick={() => createUsageTab()}
        onClaudeClick={() => createClaudeMdTab()}
        onMCPClick={() => createMCPTab()}
        onSettingsClick={(tabId?: SettingsTabId) => createSettingsTab(tabId)}
        onInfoClick={() => setShowNFO(true)}
      />
      
      {/* Topbar - Commented out since navigation moved to titlebar */}
      {/* <Topbar
        onClaudeClick={() => createClaudeMdTab()}
        onSettingsClick={() => createSettingsTab()}
        onUsageClick={() => createUsageTab()}
        onMCPClick={() => createMCPTab()}
        onInfoClick={() => setShowNFO(true)}
        onAgentsClick={() => setShowAgentsModal(true)}
      /> */}
      
      
      
      {/* Main Content */}
      <div className="flex-1 overflow-hidden">
        {renderContent()}
      </div>
      
      {/* NFO Credits Modal */}
      {showNFO && <NFOCredits onClose={() => setShowNFO(false)} />}

      {/* GSDT 会话恢复对话框 */}
      <GsdResumeDialog />
      
      
      {/* Claude Binary Dialog */}
      <ClaudeBinaryDialog
        open={showClaudeBinaryDialog}
        onOpenChange={setShowClaudeBinaryDialog}
        onSuccess={() => {
          setToast({ message: "Claude binary path saved successfully", type: "success" });
          // Trigger a refresh of the Claude version check
          window.location.reload();
        }}
        onError={(message) => setToast({ message, type: "error" })}
      />

      {/* File picker modal for selecting project directory */}
      {showProjectPicker && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-background/80 backdrop-blur-sm">
          <div className="w-full max-w-2xl h-[600px] bg-background border rounded-lg shadow-lg">
            <FilePicker
              basePath={homeDirectory}
              onSelect={async (entry) => {
                if (entry.is_directory) {
                  // Create or open a project for this directory
                  try {
                    const project = await api.createProject(entry.path);
                    setShowProjectPicker(false);
                    await loadProjects();
                    await handleProjectClick(project);
                  } catch (err) {
                    console.error('Failed to create project:', err);
                    setError('Failed to create project for the selected directory.');
                  }
                }
              }}
              onClose={() => setShowProjectPicker(false)}
            />
          </div>
        </div>
      )}
      
      {/* Toast Container */}
      <ToastContainer>
        {toast && (
          <Toast
            message={toast.message}
            type={toast.type}
            onDismiss={() => setToast(null)}
          />
        )}
      </ToastContainer>

      {/* File picker modal for selecting project directory */}
      {showProjectPicker && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-background/80 backdrop-blur-sm">
          <div className="w-full max-w-2xl h-[600px] bg-background border rounded-lg shadow-lg">
            <FilePicker
              basePath={homeDirectory}
              onSelect={async (entry) => {
                if (entry.is_directory) {
                  // Create or open a project for this directory
                  try {
                    const project = await api.createProject(entry.path);
                    setShowProjectPicker(false);
                    await loadProjects();
                    // Load sessions for the selected project
                    await handleProjectClick(project);
                  } catch (err) {
                    console.error('Failed to create project:', err);
                    setError('Failed to create project for the selected directory.');
                  }
                }
              }}
              onClose={() => setShowProjectPicker(false)}
            />
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * Main App component - Wraps the app with providers
 */
function App() {
  const [showIntro, setShowIntro] = useState(() => {
    // Read cached preference synchronously to avoid any initial flash
    try {
      const cached = typeof window !== 'undefined'
        ? window.localStorage.getItem('app_setting:startup_intro_enabled')
        : null;
      if (cached === 'true') return true;
      if (cached === 'false') return false;
    } catch (_ignore) {}
    return true; // default if no cache
  });

  useEffect(() => {
    let timer: number | undefined;
    (async () => {
      try {
        const pref = await api.getSetting('startup_intro_enabled');
        const enabled = pref === null ? true : pref === 'true';
        if (enabled) {
          // keep intro visible and hide after duration
          timer = window.setTimeout(() => setShowIntro(false), 2000);
        } else {
          // user disabled intro: hide immediately to avoid any overlay delay
          setShowIntro(false);
        }
      } catch (err) {
        // On failure, show intro once to keep UX consistent
        timer = window.setTimeout(() => setShowIntro(false), 2000);
      }
    })();
    return () => {
      if (timer) window.clearTimeout(timer);
    };
  }, []);

  return (
    <ThemeProvider>
      <TooltipProvider>
        <TabProvider>
          <AppContent />
          <StartupIntro visible={showIntro} />
        </TabProvider>
      </TooltipProvider>
    </ThemeProvider>
  );
}

export default App;
