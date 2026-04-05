import React, { useState, useEffect } from "react";
import { Folder, AlertCircle, CheckCircle, Search, Users } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { api } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

interface TeamleadAgent {
  id?: number | string;
  project_id?: string;
  name: string;
  icon?: string;
  color?: string;
  nickname?: string;
  gender?: string;
  agent_type?: string;
  description?: string;
  system_prompt?: string;
  default_task?: string;
  model?: string;
  tools?: string;
  enable_file_read?: boolean;
  enable_file_write?: boolean;
  enable_network?: boolean;
  hooks?: string;
  settings?: string;
  created_at?: string;
  updated_at?: string;
}

interface DirectoryStatus {
  is_empty: boolean;
  has_workspace_marker: boolean;
  is_valid_workspace: boolean;
  error: string | null;
}

interface SelectedTeamlead {
  id: string;
  name: string;
  nickname?: string;
  gender?: string;
  prompt?: string;
  model?: string;
  color?: string;
}

interface PresetVariant {
  id: string;
  name: string;
  description: string;
  member_count: number;
  member_roles: string[];
}

interface PresetProject {
  id: string;
  name: string;
  description: string;
  icon: string;
  member_count: number;
  member_roles: string[];
  variants: PresetVariant[];
}

interface CreateProjectDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onConfirm: (project: { name: string; projectCode?: string; description: string; workDir: string; teamlead?: SelectedTeamlead; pm?: SelectedTeamlead; gsdtEnabled?: boolean; gsdtAutoStart?: boolean }) => void;
  onPresetConfirm?: (preset: { presetId: string; presetName: string; projectName: string; workDir: string; variant?: string }) => void;
  isLoading?: boolean;
  onLoadingChange?: (isLoading: boolean) => void;
}

type DialogMode = "custom" | "preset";

export const CreateProjectDialog: React.FC<CreateProjectDialogProps> = ({
  isOpen,
  onClose,
  onConfirm,
  onPresetConfirm,
  isLoading = false,
  onLoadingChange,
}) => {
  const [mode, setMode] = useState<DialogMode>("custom");

  // Custom project state
  const [name, setName] = useState("");
  const [projectCode, setProjectCode] = useState("");
  const [description, setDescription] = useState("");
  const [workDir, setWorkDir] = useState("");
  const [nameError, setNameError] = useState(false);
  const [workDirError, setWorkDirError] = useState<string | null>(null);
  const [workDirStatus, setWorkDirStatus] = useState<"empty" | "workspace" | "invalid" | null>(null);
  /** 默认关闭：普通自定义项目不应自动跑 GSDT 立项 */
  const [gsdtEnabled, setGsdtEnabled] = useState(false);
  /** 仅在勾选 GSDT 时有效：创建完成后是否自动发系统消息触发 /gsdt:new-project --auto */
  const [gsdtAutoStart, setGsdtAutoStart] = useState(false);
  const [teamleads, setTeamleads] = useState<TeamleadAgent[]>([]);
  const [selectedTeamlead, setSelectedTeamlead] = useState<string>("new");
  const [pms, setPms] = useState<TeamleadAgent[]>([]);
  const [selectedPm, setSelectedPm] = useState<string>("new");

  // Preset project state
  const [presetProjects, setPresetProjects] = useState<PresetProject[]>([]);
  const [selectedPreset, setSelectedPreset] = useState<string | null>(null);
  const [selectedVariant, setSelectedVariant] = useState<string | null>(null);
  const [presetProjectName, setPresetProjectName] = useState("");
  const [presetProjectNameError, setPresetProjectNameError] = useState(false);
  const [presetWorkDir, setPresetWorkDir] = useState("");
  const [presetWorkDirError, setPresetWorkDirError] = useState<string | null>(null);
  const [presetWorkDirStatus, setPresetWorkDirStatus] = useState<"empty" | "workspace" | "invalid" | null>(null);

  useEffect(() => {
    if (isOpen) {
      api.listTeamleads()
        .then((data) => setTeamleads(data as unknown as TeamleadAgent[]))
        .catch(err => console.error("Failed to load teamleads:", err));
      api.listPms()
        .then((data) => setPms(data as unknown as TeamleadAgent[]))
        .catch(err => console.error("Failed to load PMs:", err));
      invoke<PresetProject[]>("storage_list_preset_projects")
        .then((data) => {
          setPresetProjects(data);
          if (data.length > 0 && !selectedPreset) {
            setSelectedPreset(data[0].id);
            if (data[0].variants?.length > 0) {
              setSelectedVariant(data[0].variants[0].id);
            }
          }
        })
        .catch(err => console.error("Failed to load preset projects:", err));
    }
  }, [isOpen]);

  const handleOpenFolder = async (
    setDir: (v: string) => void,
    setError: (v: string | null) => void,
    setStatus: (v: "empty" | "workspace" | "invalid" | null) => void,
  ) => {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({
        directory: true,
        multiple: false,
        title: "选择工作空间",
      });
      if (selected) {
        const path = selected as string;
        setDir(path);
        setError(null);
        setStatus(null);

        const status = await invoke<DirectoryStatus>("check_directory_status", { path });

        if (status.error) {
          setError(status.error);
          setStatus("invalid");
          return;
        }

        if (status.has_workspace_marker) {
          setStatus("workspace");
          setError(null);
        } else if (status.is_empty) {
          await invoke("create_workspace_marker", { path });
          setStatus("empty");
          setError(null);
        } else {
          setError("请选择空文件夹或已初始化的工作空间");
          setStatus("invalid");
        }
      }
    } catch (error) {
      console.error("Failed to open folder dialog:", error);
    }
  };

  const handleConfirm = () => {
    if (!name.trim()) {
      setNameError(true);
      return;
    }
    if (!workDir.trim()) {
      setWorkDirError("请选择工作空间");
      return;
    }
    if (workDirStatus === "invalid") {
      setWorkDirError("请选择空文件夹或已初始化的工作空间");
      return;
    }
    onLoadingChange?.(true);

    let teamlead: SelectedTeamlead | undefined;
    if (selectedTeamlead !== "new") {
      const selected = teamleads.find(t => String(t.id) === selectedTeamlead);
      if (selected) {
        teamlead = {
          id: String(selected.id || ""),
          name: selected.name,
          nickname: selected.nickname,
          gender: selected.gender,
          prompt: selected.system_prompt || "",
          model: selected.model,
          color: selected.color,
        };
      }
    }
    let pm: SelectedTeamlead | undefined;
    if (selectedPm !== "new") {
      const selected = pms.find(t => String(t.id) === selectedPm);
      if (selected) {
        pm = {
          id: String(selected.id || ""),
          name: selected.name,
          nickname: selected.nickname,
          gender: selected.gender,
          prompt: selected.system_prompt || "",
          model: selected.model,
          color: selected.color,
        };
      }
    }

    onConfirm({
      name: name.trim(),
      projectCode: projectCode.trim() || undefined,
      description: description.trim(),
      workDir: workDir.trim(),
      teamlead,
      pm,
      gsdtEnabled,
      gsdtAutoStart: gsdtEnabled && gsdtAutoStart,
    });
    resetForm();
  };

  const handlePresetConfirm = () => {
    if (!selectedPreset) return;
    if (!presetProjectName.trim()) {
      setPresetProjectNameError(true);
      return;
    }
    if (!presetWorkDir.trim()) {
      setPresetWorkDirError("请选择工作空间");
      return;
    }
    if (presetWorkDirStatus === "invalid") {
      setPresetWorkDirError("请选择空文件夹或已初始化的工作空间");
      return;
    }
    onLoadingChange?.(true);
    onPresetConfirm?.({ presetId: selectedPreset, presetName: selectedPresetInfo?.name || "", projectName: presetProjectName.trim(), workDir: presetWorkDir.trim(), variant: selectedVariant || undefined });
    resetForm();
  };

  const resetForm = () => {
    setName("");
    setProjectCode("");
    setDescription("");
    setWorkDir("");
    setNameError(false);
    setWorkDirError(null);
    setWorkDirStatus(null);
    setGsdtEnabled(false);
    setGsdtAutoStart(false);
    setSelectedTeamlead("new");
    setSelectedPm("new");
    setPresetProjectName("");
    setPresetProjectNameError(false);
    setPresetWorkDir("");
    setPresetWorkDirError(null);
    setPresetWorkDirStatus(null);
    setSelectedVariant(null);
  };

  const handleClose = () => {
    resetForm();
    onClose();
  };

  const selectedPresetInfo = presetProjects.find(p => p.id === selectedPreset);

  return (
    <Dialog open={isOpen} onOpenChange={(open) => !open && handleClose()}>
      <DialogContent className="sm:max-w-[540px] max-h-[85vh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>新建项目</DialogTitle>
          <DialogDescription>
            创建自定义项目，或使用预置模板快速开始。
          </DialogDescription>
        </DialogHeader>

        {/* Mode tabs */}
        <div className="flex gap-1 p-1 bg-muted rounded-lg">
          <button
            onClick={() => setMode("custom")}
            className={`flex-1 flex items-center justify-center gap-2 px-3 py-2 text-sm font-medium rounded-md transition-colors ${
              mode === "custom"
                ? "bg-background text-foreground shadow-sm"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            <Search className="w-4 h-4" />
            自定义项目
          </button>
          <button
            onClick={() => setMode("preset")}
            className={`flex-1 flex items-center justify-center gap-2 px-3 py-2 text-sm font-medium rounded-md transition-colors ${
              mode === "preset"
                ? "bg-background text-foreground shadow-sm"
                : "text-muted-foreground hover:text-foreground"
            }`}
          >
            <Users className="w-4 h-4" />
            预置模板
          </button>
        </div>

        {mode === "custom" ? (
          <div className="grid gap-4 py-2">
            {/* 项目名 */}
            <div className="grid gap-2">
              <Label htmlFor="project-name">
                项目名 <span className="text-red-500">*</span>
              </Label>
              <Input
                id="project-name"
                placeholder="请输入项目名称"
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                  if (e.target.value.trim()) {
                    setNameError(false);
                  }
                }}
                className={nameError ? "border-red-500" : ""}
              />
              {nameError && (
                <p className="text-xs text-red-500">请输入项目名称</p>
              )}
            </div>

            {/* Team Lead 选择 */}
            <div className="grid gap-2">
              <Label htmlFor="teamlead">Team Lead</Label>
              <Select value={selectedTeamlead} onValueChange={setSelectedTeamlead}>
                <SelectTrigger>
                  <SelectValue placeholder="选择 Team Lead" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="new">New Teamlead（新建）</SelectItem>
                  {teamleads.map((teamlead) => (
                    <SelectItem key={String(teamlead.id)} value={String(teamlead.id || "")}>
                      {teamlead.nickname || teamlead.name} ({teamlead.name})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            {/* PM 选择 */}
            <div className="grid gap-2">
              <Label htmlFor="pm">PM</Label>
              <Select value={selectedPm} onValueChange={setSelectedPm}>
                <SelectTrigger>
                  <SelectValue placeholder="选择 PM" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="new">New PM（新建）</SelectItem>
                  {pms.map((pmItem) => (
                    <SelectItem key={String(pmItem.id)} value={String(pmItem.id || "")}>
                      {pmItem.nickname || pmItem.name} ({pmItem.name})
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            {/* 项目描述 / Idea */}
            <div className="grid gap-2">
              <Label htmlFor="project-description">项目 Idea</Label>
              <Textarea
                id="project-description"
                placeholder="描述你想做什么，可以是一句话的模糊想法，也可以是详细的需求文档。系统会自动进行调研、分析、规划。"
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                rows={4}
              />
            </div>

            {/* 工作空间 */}
            <div className="grid gap-2">
              <Label>工作空间</Label>
              <div className="flex gap-2">
                <div className="relative flex-1">
                  <Input
                    placeholder="点击右侧按钮选择文件夹"
                    value={workDir}
                    readOnly
                    className={`flex-1 bg-muted pr-10 ${
                      workDirStatus === "workspace"
                        ? "border-green-500"
                        : workDirStatus === "invalid"
                        ? "border-red-500"
                        : ""
                    }`}
                  />
                  {workDir && (
                    <div className="absolute right-3 top-1/2 -translate-y-1/2">
                      {workDirStatus === "workspace" ? (
                        <CheckCircle className="w-4 h-4 text-green-500" />
                      ) : workDirStatus === "empty" ? (
                        <CheckCircle className="w-4 h-4 text-blue-500" />
                      ) : workDirStatus === "invalid" ? (
                        <AlertCircle className="w-4 h-4 text-red-500" />
                      ) : null}
                    </div>
                  )}
                </div>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => handleOpenFolder(setWorkDir, setWorkDirError, setWorkDirStatus)}
                  className="gap-2"
                >
                  <Folder className="w-4 h-4" />
                  选择
                </Button>
              </div>
              {workDirError && (
                <p className="text-xs text-red-500">{workDirError}</p>
              )}
              {workDirStatus === "workspace" && (
                <p className="text-xs text-green-600">已识别为工作空间</p>
              )}
              {workDirStatus === "empty" && (
                <p className="text-xs text-blue-600">已创建新的工作空间</p>
              )}
            </div>

            <div className="grid gap-3 rounded-lg border border-border p-3 bg-muted/30">
              <label className="flex items-start gap-2 text-sm cursor-pointer">
                <input
                  type="checkbox"
                  className="mt-0.5 rounded border-input"
                  checked={gsdtEnabled}
                  onChange={(e) => {
                    const checked = e.target.checked;
                    setGsdtEnabled(checked);
                    if (!checked) setGsdtAutoStart(false);
                  }}
                />
                <span>
                  <span className="font-medium">启用 GSDT 流程</span>
                  <span className="block text-muted-foreground text-xs mt-0.5">
                    勾选后才会在你选择的<strong className="text-foreground/90">工作目录</strong>下安装 GSDT，并启用消息路由与 GSDT 相关提示；未勾选则不会执行任何 GSDT 安装或命令。
                  </span>
                </span>
              </label>
              {gsdtEnabled && (
                <label className="flex items-start gap-2 text-sm cursor-pointer pl-6">
                  <input
                    type="checkbox"
                    className="mt-0.5 rounded border-input"
                    checked={gsdtAutoStart}
                    onChange={(e) => setGsdtAutoStart(e.target.checked)}
                  />
                  <span>
                    <span className="font-medium">创建完成后自动启动 GSDT 立项</span>
                    <span className="block text-muted-foreground text-xs mt-0.5">
                      初始化结束后在聊天中自动发送系统消息，引导 PM 在项目目录执行{" "}
                      <code className="text-xs bg-muted px-1 rounded">/gsdt:new-project --auto</code>
                      （无需先在聊天里输入）。
                    </span>
                  </span>
                </label>
              )}
            </div>
          </div>
        ) : (
          <div className="grid gap-4 py-2">
            {/* 预置模板列表 */}
            {presetProjects.map((preset) => {
              const hasVariants = preset.variants && preset.variants.length > 0;
              const activeVariant = hasVariants
                ? preset.variants.find(v => v.id === selectedVariant) || preset.variants[0]
                : null;
              const displayRoles = activeVariant ? activeVariant.member_roles : preset.member_roles;

              return (
                <div key={preset.id}>
                  <button
                    onClick={() => {
                      setSelectedPreset(preset.id);
                      if (hasVariants && !selectedVariant) {
                        setSelectedVariant(preset.variants[0].id);
                      }
                    }}
                    className={`w-full text-left p-4 rounded-lg border-2 transition-colors ${
                      selectedPreset === preset.id
                        ? "border-primary bg-primary/5"
                        : "border-border hover:border-primary/50"
                    }`}
                  >
                    <div className="flex items-start gap-3">
                      <span className="text-2xl">{preset.icon}</span>
                      <div className="flex-1 min-w-0">
                        <div className="font-medium">{preset.name}</div>
                        <p className="text-sm text-muted-foreground mt-1">{preset.description}</p>
                      </div>
                    </div>
                  </button>

                  {/* Variant selector */}
                  {selectedPreset === preset.id && hasVariants && (
                    <div className="mt-3 space-y-2">
                      <Label className="text-xs text-muted-foreground">评审模式</Label>
                      <div className="grid grid-cols-2 gap-2">
                        {preset.variants.map((v) => (
                          <button
                            key={v.id}
                            onClick={() => setSelectedVariant(v.id)}
                            className={`text-left p-3 rounded-lg border transition-colors ${
                              selectedVariant === v.id
                                ? "border-primary bg-primary/5 ring-1 ring-primary/30"
                                : "border-border hover:border-primary/40"
                            }`}
                          >
                            <div className="font-medium text-sm">{v.name}</div>
                            <p className="text-xs text-muted-foreground mt-0.5">{v.description}</p>
                          </button>
                        ))}
                      </div>
                      <div className="flex flex-wrap gap-1.5 mt-1">
                        {displayRoles.map((role) => (
                          <span
                            key={role}
                            className="inline-flex items-center px-2 py-0.5 rounded-full text-xs font-medium bg-secondary text-secondary-foreground"
                          >
                            {role}
                          </span>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}

            {presetProjects.length === 0 && (
              <div className="text-center py-8 text-muted-foreground">
                暂无预置模板
              </div>
            )}

            {/* 项目名 */}
            {selectedPresetInfo && (
              <div className="grid gap-2">
                <Label htmlFor="preset-project-name">
                  项目名 <span className="text-red-500">*</span>
                </Label>
                <Input
                  id="preset-project-name"
                  placeholder="为这个项目起个名字"
                  value={presetProjectName}
                  onChange={(e) => {
                    setPresetProjectName(e.target.value);
                    if (e.target.value.trim()) {
                      setPresetProjectNameError(false);
                    }
                  }}
                  className={presetProjectNameError ? "border-red-500" : ""}
                />
                {presetProjectNameError && (
                  <p className="text-xs text-red-500">请输入项目名称</p>
                )}
              </div>
            )}

            {/* 工作空间选择 */}
            {selectedPresetInfo && (
              <div className="grid gap-2">
                <Label>工作空间</Label>
                <div className="flex gap-2">
                  <div className="relative flex-1">
                    <Input
                      placeholder="点击右侧按钮选择文件夹"
                      value={presetWorkDir}
                      readOnly
                      className={`flex-1 bg-muted pr-10 ${
                        presetWorkDirStatus === "workspace"
                          ? "border-green-500"
                          : presetWorkDirStatus === "invalid"
                          ? "border-red-500"
                          : ""
                      }`}
                    />
                    {presetWorkDir && (
                      <div className="absolute right-3 top-1/2 -translate-y-1/2">
                        {presetWorkDirStatus === "workspace" ? (
                          <CheckCircle className="w-4 h-4 text-green-500" />
                        ) : presetWorkDirStatus === "empty" ? (
                          <CheckCircle className="w-4 h-4 text-blue-500" />
                        ) : presetWorkDirStatus === "invalid" ? (
                          <AlertCircle className="w-4 h-4 text-red-500" />
                        ) : null}
                      </div>
                    )}
                  </div>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => handleOpenFolder(setPresetWorkDir, setPresetWorkDirError, setPresetWorkDirStatus)}
                    className="gap-2"
                  >
                    <Folder className="w-4 h-4" />
                    选择
                  </Button>
                </div>
                {presetWorkDirError && (
                  <p className="text-xs text-red-500">{presetWorkDirError}</p>
                )}
                {presetWorkDirStatus === "workspace" && (
                  <p className="text-xs text-green-600">已识别为工作空间</p>
                )}
                {presetWorkDirStatus === "empty" && (
                  <p className="text-xs text-blue-600">已创建新的工作空间</p>
                )}
              </div>
            )}
          </div>
        )}

        <DialogFooter>
          <Button variant="outline" onClick={handleClose} disabled={isLoading}>
            取消
          </Button>
          {mode === "custom" ? (
            <Button onClick={handleConfirm} disabled={isLoading}>
              {isLoading ? "创建中..." : "创建"}
            </Button>
          ) : (
            <Button
              onClick={handlePresetConfirm}
              disabled={isLoading || !selectedPreset || !presetProjectName.trim() || !presetWorkDir.trim()}
            >
              {isLoading ? "创建中..." : "创建"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
