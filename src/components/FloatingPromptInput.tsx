import React, { useState, useRef, useEffect } from "react";
import { motion, AnimatePresence } from "framer-motion";
import {
  Send,
  Maximize2,
  Minimize2,
  ChevronUp,
  Sparkles,
  Zap,
  Square,
  Brain,
  Lightbulb,
  Cpu,
  Rocket,
  
} from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Popover } from "@/components/ui/popover";
import { Textarea } from "@/components/ui/textarea";
import { TooltipSimple, Tooltip, TooltipTrigger, TooltipContent } from "@/components/ui/tooltip-modern";
import { FilePicker } from "./FilePicker";
import { SlashCommandPicker } from "./SlashCommandPicker";
import { AgentPicker } from "./AgentPicker";
import { ImagePreview } from "./ImagePreview";
import { type FileEntry, type SlashCommand, type Agent } from "@/lib/api";

// ── ContentEditable @mention 解析/序列化（主输入区用，避免 textarea+镜像 导致名称后长空白）────────────────
const MENTION_DATA_ID = "data-project-agent-id";
const MENTION_DATA_ATTR = "data-mention";

type Segment = { type: "text"; value: string } | { type: "mention"; id: string; displayName: string };

function parsePromptToSegments(prompt: string): Segment[] {
  const segments: Segment[] = [];
  const re = /@\[([^\]]+)\]([^\s@]*)/g;
  let lastEnd = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(prompt)) !== null) {
    if (m.index > lastEnd) segments.push({ type: "text", value: prompt.slice(lastEnd, m.index) });
    segments.push({ type: "mention", id: m[1], displayName: m[2] });
    lastEnd = m.index + m[0].length;
  }
  if (lastEnd < prompt.length) segments.push({ type: "text", value: prompt.slice(lastEnd) });
  return segments.length ? segments : [{ type: "text", value: prompt }];
}

/** 把 @ 后的序列化片段转为仅显示名，供 Agent Picker 搜索框展示（避免出现 [uuid]名字） */
function mentionSliceToSearchQuery(slice: string): string {
  const m = slice.match(/^\[[^\]]+\](.*)$/);
  return m ? m[1] : slice;
}

function setEditableContentFromPrompt(container: HTMLElement, prompt: string): void {
  container.innerHTML = "";
  if (!prompt.trim()) return;
  const segments = parsePromptToSegments(prompt);
  const frag = document.createDocumentFragment();
  for (const seg of segments) {
    if (seg.type === "text") {
      frag.appendChild(document.createTextNode(seg.value));
    } else {
      const span = document.createElement("span");
      span.setAttribute(MENTION_DATA_ATTR, "true");
      span.setAttribute(MENTION_DATA_ID, seg.id);
      span.setAttribute("contenteditable", "false");
      span.className = "mention-inline bg-primary/10 text-primary rounded px-0.5 mx-0.5";
      span.textContent = `@${seg.displayName}`;
      frag.appendChild(span);
    }
  }
  container.appendChild(frag);
}

function serializeContentEditable(container: HTMLElement): string {
  const parts: string[] = [];
  function walk(node: Node) {
    if (node.nodeType === Node.TEXT_NODE) {
      parts.push(node.textContent ?? "");
      return;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return;
    const el = node as HTMLElement;
    if (el.getAttribute(MENTION_DATA_ATTR) === "true") {
      const id = el.getAttribute(MENTION_DATA_ID) ?? "";
      const name = (el.textContent ?? "").replace(/^@/, "");
      parts.push(`@[${id}]${name}`);
      return;
    }
    for (let i = 0; i < node.childNodes.length; i++) walk(node.childNodes[i]);
  }
  walk(container);
  return parts.join("");
}

/** 获取 contenteditable 内光标在「序列化字符串」中的偏移 */
function getCursorOffsetInSerialized(container: HTMLElement): number {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0) return 0;
  const range = sel.getRangeAt(0);
  if (range.startContainer === container) {
    const nodeLen = (n: Node): number => {
      if (n.nodeType === Node.TEXT_NODE) return (n.textContent ?? "").length;
      if (n.nodeType !== Node.ELEMENT_NODE) return 0;
      const e = n as HTMLElement;
      if (e.getAttribute(MENTION_DATA_ATTR) === "true") {
        const id = e.getAttribute(MENTION_DATA_ID) ?? "";
        const name = (e.textContent ?? "").replace(/^@/, "");
        return `@[${id}]${name}`.length;
      }
      let s = 0;
      e.childNodes.forEach((c) => { s += nodeLen(c); });
      return s;
    };
    let off = 0;
    for (let i = 0; i < range.startOffset && i < container.childNodes.length; i++) {
      off += nodeLen(container.childNodes[i]);
    }
    return off;
  }
  let offset = 0;
  function walk(node: Node): boolean {
    if (node.nodeType === Node.TEXT_NODE) {
      const len = (node.textContent ?? "").length;
      if (node === range.startContainer) {
        offset += range.startOffset;
        return true;
      }
      offset += len;
      return false;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return false;
    const el = node as HTMLElement;
    if (el.getAttribute(MENTION_DATA_ATTR) === "true") {
      const id = el.getAttribute(MENTION_DATA_ID) ?? "";
      const name = (el.textContent ?? "").replace(/^@/, "");
      const len = `@[${id}]${name}`.length;
      if (node === range.startContainer) {
        offset += Math.min(range.startOffset, len);
        return true;
      }
      offset += len;
      return false;
    }
    for (let i = 0; i < node.childNodes.length; i++) if (walk(node.childNodes[i])) return true;
    return false;
  }
  for (let i = 0; i < container.childNodes.length; i++) if (walk(container.childNodes[i])) break;
  return offset;
}

/** 根据序列化字符串的 [startOffset, endOffset) 在 container 内创建 Range，用于替换「@」+ 查询为 mention */
function getRangeForSerializedOffsets(container: HTMLElement, startOffset: number, endOffset: number): Range | null {
  const range = document.createRange();
  let current = 0;
  let startSet = false;
  let endSet = false;
  function walk(node: Node): boolean {
    if (node.nodeType === Node.TEXT_NODE) {
      const len = (node.textContent ?? "").length;
      if (!startSet && current + len > startOffset) {
        range.setStart(node, startOffset - current);
        startSet = true;
      }
      if (!endSet && current + len >= endOffset) {
        range.setEnd(node, endOffset - current);
        endSet = true;
        return true;
      }
      current += len;
      return false;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return false;
    const el = node as HTMLElement;
    if (el.getAttribute(MENTION_DATA_ATTR) === "true") {
      const id = el.getAttribute(MENTION_DATA_ID) ?? "";
      const name = (el.textContent ?? "").replace(/^@/, "");
      const len = `@[${id}]${name}`.length;
      if (!startSet && current + len > startOffset) {
        range.setStart(node, 0);
        startSet = true;
      }
      if (!endSet && current + len >= endOffset) {
        range.setEnd(node, 1);
        endSet = true;
        return true;
      }
      current += len;
      return false;
    }
    for (let i = 0; i < node.childNodes.length; i++) if (walk(node.childNodes[i])) return endSet;
    return endSet;
  }
  for (let i = 0; i < container.childNodes.length; i++) if (walk(container.childNodes[i])) break;
  return startSet && endSet ? range : null;
}

/** 在 contenteditable 当前选区插入 mention span，并移动光标到其后 */
function insertMentionSpanAtSelection(_container: HTMLElement, id: string, displayName: string): void {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0) return;
  const range = sel.getRangeAt(0);
  const span = document.createElement("span");
  span.setAttribute(MENTION_DATA_ATTR, "true");
  span.setAttribute(MENTION_DATA_ID, id);
  span.setAttribute("contenteditable", "false");
  span.className = "mention-inline bg-primary/10 text-primary rounded px-0.5 mx-0.5";
  span.textContent = `@${displayName}`;
  range.deleteContents();
  range.insertNode(span);
  range.setStartAfter(span);
  range.collapse(true);
  const space = document.createTextNode(" ");
  span.parentNode?.insertBefore(space, span.nextSibling);
  range.setStartAfter(space);
  range.collapse(true);
  sel.removeAllRanges();
  sel.addRange(range);
}

function placeCursorAtEnd(container: HTMLElement): void {
  const sel = window.getSelection();
  if (!sel) return;
  const range = document.createRange();
  range.selectNodeContents(container);
  range.collapse(false);
  sel.removeAllRanges();
  sel.addRange(range);
}

// Conditional import for Tauri webview window
let tauriGetCurrentWebviewWindow: any;
try {
  if (typeof window !== 'undefined' && window.__TAURI__) {
    tauriGetCurrentWebviewWindow = require("@tauri-apps/api/webviewWindow").getCurrentWebviewWindow;
  }
} catch (e) {
  console.log('[FloatingPromptInput] Tauri webview API not available, using web mode');
}

// Web-compatible replacement
const getCurrentWebviewWindow = tauriGetCurrentWebviewWindow || (() => ({ listen: () => Promise.resolve(() => {}) }));

interface FloatingPromptInputProps {
  /**
   * Callback when prompt is sent
   */
  onSend: (prompt: string, model: "sonnet" | "opus") => void;
  /**
   * Whether the input is loading
   */
  isLoading?: boolean;
  /**
   * Whether the input is disabled
   */
  disabled?: boolean;
  /**
   * Default model to select
   */
  defaultModel?: "sonnet" | "opus";
  /**
   * Project path for file picker
   */
  projectPath?: string;
  /**
   * Project ID for message dispatching (used with onSendToAgent)
   */
  projectId?: string;
  /**
   * Callback for sending messages to agents via @ mention
   * If provided, messages with @username will be dispatched to the agent
   */
  onSendToAgent?: (prompt: string) => Promise<void>;
  /**
   * Optional className for styling
   */
  className?: string;
  /**
   * Callback when cancel is clicked (only during loading)
   */
  onCancel?: () => void;
  /**
   * Extra menu items to display in the prompt bar
   */
  extraMenuItems?: React.ReactNode;
}

export interface FloatingPromptInputRef {
  addImage: (imagePath: string) => void;
}

/**
 * Thinking mode type definition
 */
type ThinkingMode = "auto" | "think" | "think_hard" | "think_harder" | "ultrathink";

/**
 * Thinking mode configuration
 */
type ThinkingModeConfig = {
  id: ThinkingMode;
  name: string;
  description: string;
  level: number; // 0-4 for visual indicator
  phrase?: string; // The phrase to append
  icon: React.ReactNode;
  color: string;
  shortName: string;
};

const THINKING_MODES: ThinkingModeConfig[] = [
  {
    id: "auto",
    name: "Auto",
    description: "Let Claude decide",
    level: 0,
    icon: <Sparkles className="h-3.5 w-3.5" />,
    color: "text-muted-foreground",
    shortName: "A"
  },
  {
    id: "think",
    name: "Think",
    description: "Basic reasoning",
    level: 1,
    phrase: "think",
    icon: <Lightbulb className="h-3.5 w-3.5" />,
    color: "text-primary",
    shortName: "T"
  },
  {
    id: "think_hard",
    name: "Think Hard",
    description: "Deeper analysis",
    level: 2,
    phrase: "think hard",
    icon: <Brain className="h-3.5 w-3.5" />,
    color: "text-primary",
    shortName: "T+"
  },
  {
    id: "think_harder",
    name: "Think Harder",
    description: "Extensive reasoning",
    level: 3,
    phrase: "think harder",
    icon: <Cpu className="h-3.5 w-3.5" />,
    color: "text-primary",
    shortName: "T++"
  },
  {
    id: "ultrathink",
    name: "Ultrathink",
    description: "Maximum computation",
    level: 4,
    phrase: "ultrathink",
    icon: <Rocket className="h-3.5 w-3.5" />,
    color: "text-primary",
    shortName: "Ultra"
  }
];

/**
 * ThinkingModeIndicator component - Shows visual indicator bars for thinking level
 */
const ThinkingModeIndicator: React.FC<{ level: number; color?: string }> = ({ level, color: _color }) => {
  const getBarColor = (barIndex: number) => {
    if (barIndex > level) return "bg-muted";
    return "bg-primary";
  };
  
  return (
    <div className="flex items-center gap-0.5">
      {[1, 2, 3, 4].map((i) => (
        <div
          key={i}
          className={cn(
            "w-1 h-3 rounded-full transition-all duration-200",
            getBarColor(i),
            i <= level && "shadow-sm"
          )}
        />
      ))}
    </div>
  );
};

type Model = {
  id: "sonnet" | "opus";
  name: string;
  description: string;
  icon: React.ReactNode;
  shortName: string;
  color: string;
};

const MODELS: Model[] = [
  {
    id: "sonnet",
    name: "Claude 4 Sonnet",
    description: "Faster, efficient for most tasks",
    icon: <Zap className="h-3.5 w-3.5" />,
    shortName: "S",
    color: "text-primary"
  },
  {
    id: "opus",
    name: "Claude 4 Opus",
    description: "More capable, better for complex tasks",
    icon: <Zap className="h-3.5 w-3.5" />,
    shortName: "O",
    color: "text-primary"
  }
];

/**
 * FloatingPromptInput component - Fixed position prompt input with model picker
 * 
 * @example
 * const promptRef = useRef<FloatingPromptInputRef>(null);
 * <FloatingPromptInput
 *   ref={promptRef}
 *   onSend={(prompt, model) => console.log('Send:', prompt, model)}
 *   isLoading={false}
 * />
 */
const FloatingPromptInputInner = (
  {
    onSend,
    isLoading = false,
    disabled = false,
    defaultModel = "sonnet",
    projectPath,
    projectId,
    projectId: _projectId,
    onSendToAgent,
    className,
    onCancel,
    extraMenuItems,
  }: FloatingPromptInputProps,
  ref: React.Ref<FloatingPromptInputRef>,
) => {
  const [prompt, setPrompt] = useState("");
  const [selectedModel, setSelectedModel] = useState<"sonnet" | "opus">(defaultModel);
  const [selectedThinkingMode, setSelectedThinkingMode] = useState<ThinkingMode>("auto");
  const [isExpanded, setIsExpanded] = useState(false);
  const [modelPickerOpen, setModelPickerOpen] = useState(false);
  const [thinkingModePickerOpen, setThinkingModePickerOpen] = useState(false);
  const [showFilePicker, setShowFilePicker] = useState(false);
  const [filePickerQuery, setFilePickerQuery] = useState("");
  const [showSlashCommandPicker, setShowSlashCommandPicker] = useState(false);
  const [slashCommandQuery, setSlashCommandQuery] = useState("");
  const [showAgentPicker, setShowAgentPicker] = useState(false);
  const [agentPickerQuery, setAgentPickerQuery] = useState("");
  const [cursorPosition, setCursorPosition] = useState(0);
  const [embeddedImages, setEmbeddedImages] = useState<string[]>([]);
  const [dragActive, setDragActive] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const expandedTextareaRef = useRef<HTMLTextAreaElement>(null);
  const editableRef = useRef<HTMLDivElement>(null);
  /** 当 prompt 来自 contenteditable 的序列化时跳过 prompt→editable 回写，避免覆盖用户输入 */
  const lastSerializedFromEditableRef = useRef<string | null>(null);
  /** 打开 @ 选择器时保存的选区，选择队友后先恢复再插入，否则选区在 Picker 上会插错位置 */
  const savedSelectionRangeRef = useRef<Range | null>(null);
  /** 程序化插入 mention 后 setPrompt 尚未提交时，跳过一次 prompt→editable 同步，避免用旧 prompt 覆盖 */
  const skipNextSyncRef = useRef(false);
  const unlistenDragDropRef = useRef<(() => void) | null>(null);
  const [textareaHeight, setTextareaHeight] = useState<number>(48);
  const isIMEComposingRef = useRef(false);

  // Expose a method to add images programmatically
  React.useImperativeHandle(
    ref,
    () => ({
      addImage: (imagePath: string) => {
        setPrompt(currentPrompt => {
          const existingPaths = extractImagePaths(currentPrompt);
          if (existingPaths.includes(imagePath)) {
            return currentPrompt; // Image already added
          }

          // Wrap path in quotes if it contains spaces
          const mention = imagePath.includes(' ') ? `@"${imagePath}"` : `@${imagePath}`;
          const newPrompt = currentPrompt + (currentPrompt.endsWith(' ') || currentPrompt === '' ? '' : ' ') + mention + ' ';

          setTimeout(() => {
            if (isExpanded) {
              const t = expandedTextareaRef.current;
              t?.focus();
              t?.setSelectionRange(newPrompt.length, newPrompt.length);
            } else {
              editableRef.current?.focus();
            }
          }, 0);

          return newPrompt;
        });
      }
    }),
    [isExpanded]
  );

  // Helper function to check if a file is an image
  const isImageFile = (path: string): boolean => {
    // Check if it's a data URL
    if (path.startsWith('data:image/')) {
      return true;
    }
    // Otherwise check file extension
    const ext = path.split('.').pop()?.toLowerCase();
    return ['png', 'jpg', 'jpeg', 'gif', 'svg', 'webp', 'ico', 'bmp'].includes(ext || '');
  };

  // Extract image paths from prompt text
  const extractImagePaths = (text: string): string[] => {
    console.log('[extractImagePaths] Input text length:', text.length);
    
    // Updated regex to handle both quoted and unquoted paths
    // Pattern 1: @"path with spaces or data URLs" - quoted paths
    // Pattern 2: @path - unquoted paths (continues until @ or end)
    const quotedRegex = /@"([^"]+)"/g;
    const unquotedRegex = /@([^@\n\s]+)/g;
    
    const pathsSet = new Set<string>(); // Use Set to ensure uniqueness
    
    // First, extract quoted paths (including data URLs)
    let matches = Array.from(text.matchAll(quotedRegex));
    console.log('[extractImagePaths] Quoted matches:', matches.length);
    
    for (const match of matches) {
      const path = match[1]; // No need to trim, quotes preserve exact path
      console.log('[extractImagePaths] Processing quoted path:', path.startsWith('data:') ? 'data URL' : path);
      
      // For data URLs, use as-is; for file paths, convert to absolute
      const fullPath = path.startsWith('data:') 
        ? path 
        : (path.startsWith('/') ? path : (projectPath ? `${projectPath}/${path}` : path));
      
      if (isImageFile(fullPath)) {
        pathsSet.add(fullPath);
      }
    }
    
    // Remove quoted mentions from text to avoid double-matching
    let textWithoutQuoted = text.replace(quotedRegex, '');
    
    // Then extract unquoted paths (typically file paths)
    matches = Array.from(textWithoutQuoted.matchAll(unquotedRegex));
    console.log('[extractImagePaths] Unquoted matches:', matches.length);
    
    for (const match of matches) {
      const path = match[1].trim();
      // Skip if it looks like a data URL fragment (shouldn't happen with proper quoting)
      if (path.includes('data:')) continue;
      
      console.log('[extractImagePaths] Processing unquoted path:', path);
      
      // Convert relative path to absolute if needed
      const fullPath = path.startsWith('/') ? path : (projectPath ? `${projectPath}/${path}` : path);
      
      if (isImageFile(fullPath)) {
        pathsSet.add(fullPath);
      }
    }

    const uniquePaths = Array.from(pathsSet);
    console.log('[extractImagePaths] Final extracted paths (unique):', uniquePaths.length);
    return uniquePaths;
  };

  // Update embedded images when prompt changes
  useEffect(() => {
    console.log('[useEffect] Prompt changed:', prompt);
    const imagePaths = extractImagePaths(prompt);
    console.log('[useEffect] Setting embeddedImages to:', imagePaths);
    setEmbeddedImages(imagePaths);

    // Auto-resize is disabled - height is now controlled by h-full CSS class
    // This effect still runs to keep embeddedImages in sync
  }, [prompt, projectPath, isExpanded]);

  // Set up Tauri drag-drop event listener
  useEffect(() => {
    // This effect runs only once on component mount to set up the listener.
    let lastDropTime = 0;
    let unlistenDrop: (() => void) | null = null;
    let unlistenEnter: (() => void) | null = null;
    let unlistenLeave: (() => void) | null = null;

    const setupListener = async () => {
      try {
        // If listeners from a previous mount/render are still around, clean them up.
        if (unlistenDragDropRef.current) {
          unlistenDragDropRef.current();
        }

        const webview = getCurrentWebviewWindow();

        // Listen for drag enter/over events
        const handleDragEnterOver = () => setDragActive(true);
        const handleDragLeave = () => setDragActive(false);

        // Listen for drop event
        const handleDrop = async (event: { payload: { paths: string[] } }) => {
          setDragActive(false);

          const currentTime = Date.now();
          if (currentTime - lastDropTime < 200) {
            return;
          }
          lastDropTime = currentTime;

          const droppedPaths = event.payload.paths;
          const imagePaths = droppedPaths.filter(isImageFile);

          if (imagePaths.length > 0) {
            setPrompt(currentPrompt => {
              const existingPaths = extractImagePaths(currentPrompt);
              const newPaths = imagePaths.filter(p => !existingPaths.includes(p));

              if (newPaths.length === 0) {
                return currentPrompt;
              }

              const mentionsToAdd = newPaths.map(p => {
                if (p.includes(' ')) {
                  return `@"${p}"`;
                }
                return `@${p}`;
              }).join(' ');
              const newPrompt = currentPrompt + (currentPrompt.endsWith(' ') || currentPrompt === '' ? '' : ' ') + mentionsToAdd + ' ';

              setTimeout(() => {
                if (isExpanded) {
                  const t = expandedTextareaRef.current;
                  t?.focus();
                  t?.setSelectionRange(newPrompt.length, newPrompt.length);
                } else {
                  editableRef.current?.focus();
                }
              }, 0);

              return newPrompt;
            });
          }
        };

        // Set up listeners using Tauri 2's listen API
        unlistenEnter = await webview.listen('tauri://drag-enter', handleDragEnterOver);
        unlistenEnter = await webview.listen('tauri://drag-over', handleDragEnterOver);
        unlistenLeave = await webview.listen('tauri://drag-leave', handleDragLeave);
        unlistenDrop = await webview.listen('tauri://drop', handleDrop);

        // Store cleanup function
        unlistenDragDropRef.current = () => {
          unlistenDrop?.();
          unlistenEnter?.();
          unlistenLeave?.();
        };
      } catch (error) {
        console.error('Failed to set up Tauri drag-drop listener:', error);
      }
    };

    setupListener();

    return () => {
      // On unmount, ensure we clean up the listener.
      if (unlistenDragDropRef.current) {
        unlistenDragDropRef.current();
        unlistenDragDropRef.current = null;
      }
    };
  }, []); // Empty dependency array ensures this runs only on mount/unmount.

  useEffect(() => {
    // Focus the appropriate input when expanded state changes
    if (isExpanded && expandedTextareaRef.current) {
      expandedTextareaRef.current.focus();
    } else if (!isExpanded && editableRef.current) {
      editableRef.current.focus();
    }
  }, [isExpanded]);

  // 当 prompt 由外部更新（展开栏/ addImage 等）时，把内容同步到 contenteditable
  useEffect(() => {
    if (isExpanded) return;
    if (skipNextSyncRef.current) {
      skipNextSyncRef.current = false;
      return;
    }
    if (lastSerializedFromEditableRef.current === prompt) {
      lastSerializedFromEditableRef.current = null;
      return;
    }
    const el = editableRef.current;
    if (!el) return;
    setEditableContentFromPrompt(el, prompt);
    placeCursorAtEnd(el);
    lastSerializedFromEditableRef.current = null;
  }, [prompt, isExpanded]);

  const handleEditableInput = () => {
    const el = editableRef.current;
    if (!el) return;
    const serialized = serializeContentEditable(el);
    lastSerializedFromEditableRef.current = serialized;
    setPrompt(serialized);
    setCursorPosition(0); // 仅展开栏用；contenteditable 下用 Selection API

    const offset = getCursorOffsetInSerialized(el);
    const charBefore = offset > 0 ? serialized[offset - 1] : "";

    let slashPos = -1;
    for (let i = offset - 1; i >= 0; i--) {
      if (serialized[i] === "/") {
        slashPos = i;
        break;
      }
      if (/[\s\n]/.test(serialized[i])) break;
    }
    let atPos = -1;
    for (let i = offset - 1; i >= 0; i--) {
      if (serialized[i] === "@") {
        atPos = i;
        break;
      }
      if (/[\s\n]/.test(serialized[i])) break;
    }

    if (charBefore === "/" && (offset === 1 || (offset > 1 && /\s/.test(serialized[offset - 2])))) {
      setShowSlashCommandPicker(true);
      setSlashCommandQuery("");
    } else if (slashPos !== -1) {
      setShowSlashCommandPicker(true);
      setSlashCommandQuery(serialized.slice(slashPos + 1, offset));
    } else {
      setShowSlashCommandPicker(false);
    }

    if (charBefore === "@") {
      if (projectId?.trim()) {
        const replaceRange = getRangeForSerializedOffsets(el, offset - 1, offset);
        savedSelectionRangeRef.current = replaceRange ?? window.getSelection()?.getRangeAt(0)?.cloneRange() ?? null;
        setShowAgentPicker(true);
        setAgentPickerQuery("");
      } else if (projectPath?.trim()) {
        setShowFilePicker(true);
        setFilePickerQuery("");
      }
    } else if (atPos !== -1) {
      if (projectId?.trim()) {
        const replaceRange = getRangeForSerializedOffsets(el, atPos, offset);
        savedSelectionRangeRef.current = replaceRange ?? null;
        setShowAgentPicker(true);
        setAgentPickerQuery(mentionSliceToSearchQuery(serialized.slice(atPos + 1, offset)));
      } else if (projectPath?.trim()) {
        setShowFilePicker(true);
        setFilePickerQuery(serialized.slice(atPos + 1, offset));
      }
    } else {
      setShowAgentPicker(false);
      setShowFilePicker(false);
    }
  };

  const handleTextChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    const newValue = e.target.value;
    const newCursorPosition = e.target.selectionStart || 0;

    // Height is now controlled by h-full CSS class, no auto-resize needed

    // Check if / was just typed at the beginning of input or after whitespace
    if (newValue.length > prompt.length && newValue[newCursorPosition - 1] === '/') {
      // Check if it's at the start or after whitespace
      const isStartOfCommand = newCursorPosition === 1 || 
        (newCursorPosition > 1 && /\s/.test(newValue[newCursorPosition - 2]));
      
      if (isStartOfCommand) {
        console.log('[FloatingPromptInput] / detected for slash command');
        setShowSlashCommandPicker(true);
        setSlashCommandQuery("");
        setCursorPosition(newCursorPosition);
      }
    }

    // Check if @ was just typed
    if (newValue.length > prompt.length && newValue[newCursorPosition - 1] === '@') {
      console.log('[FloatingPromptInput] @ detected, projectId:', projectId, 'projectPath:', projectPath);
      // If projectId exists, show AgentPicker for member selection
      // Otherwise, show FilePicker for file selection (fallback)
      if (projectId?.trim()) {
        setShowAgentPicker(true);
        setAgentPickerQuery("");
      } else if (projectPath?.trim()) {
        setShowFilePicker(true);
        setFilePickerQuery("");
      }
      setCursorPosition(newCursorPosition);
    }

    // Check if we're typing after / (for slash command search)
    if (showSlashCommandPicker && newCursorPosition >= cursorPosition) {
      // Find the / position before cursor
      let slashPosition = -1;
      for (let i = newCursorPosition - 1; i >= 0; i--) {
        if (newValue[i] === '/') {
          slashPosition = i;
          break;
        }
        // Stop if we hit whitespace (new word)
        if (newValue[i] === ' ' || newValue[i] === '\n') {
          break;
        }
      }

      if (slashPosition !== -1) {
        const query = newValue.substring(slashPosition + 1, newCursorPosition);
        setSlashCommandQuery(query);
      } else {
        // / was removed or cursor moved away
        setShowSlashCommandPicker(false);
        setSlashCommandQuery("");
      }
    }

    // Check if we're typing after @ (for search query)
    if (showAgentPicker && newCursorPosition >= cursorPosition) {
      // Find the @ position before cursor
      let atPosition = -1;
      for (let i = newCursorPosition - 1; i >= 0; i--) {
        if (newValue[i] === '@') {
          atPosition = i;
          break;
        }
        // Stop if we hit whitespace (new word)
        if (newValue[i] === ' ' || newValue[i] === '\n') {
          break;
        }
      }

      if (atPosition !== -1) {
        const query = newValue.substring(atPosition + 1, newCursorPosition);
        setAgentPickerQuery(mentionSliceToSearchQuery(query));
      } else {
        // @ was removed or cursor moved away
        setShowAgentPicker(false);
        setAgentPickerQuery("");
      }
    } else if (showFilePicker && newCursorPosition >= cursorPosition) {
      // Find the @ position before cursor
      let atPosition = -1;
      for (let i = newCursorPosition - 1; i >= 0; i--) {
        if (newValue[i] === '@') {
          atPosition = i;
          break;
        }
        // Stop if we hit whitespace (new word)
        if (newValue[i] === ' ' || newValue[i] === '\n') {
          break;
        }
      }

      if (atPosition !== -1) {
        const query = newValue.substring(atPosition + 1, newCursorPosition);
        setFilePickerQuery(query);
      } else {
        // @ was removed or cursor moved away
        setShowFilePicker(false);
        setFilePickerQuery("");
      }
    }

    setPrompt(newValue);
    setCursorPosition(newCursorPosition);
  };

  const handleFileSelect = (entry: FileEntry) => {
    const relativePath = entry.path.startsWith(projectPath || '')
      ? entry.path.slice((projectPath || '').length + 1)
      : entry.path;

    if (!isExpanded && editableRef.current) {
      const el = editableRef.current;
      const serialized = serializeContentEditable(el);
      const offset = getCursorOffsetInSerialized(el);
      let atPosition = -1;
      for (let i = offset - 1; i >= 0; i--) {
        if (serialized[i] === '@') {
          atPosition = i;
          break;
        }
        if (/[\s\n]/.test(serialized[i])) break;
      }
      if (atPosition === -1) {
        setShowFilePicker(false);
        return;
      }
      const beforeAt = serialized.slice(0, atPosition);
      const afterCursor = serialized.slice(offset);
      setPrompt(`${beforeAt}@${relativePath} ${afterCursor}`);
      setShowFilePicker(false);
      setFilePickerQuery("");
      setTimeout(() => editableRef.current?.focus(), 0);
      return;
    }

    if (textareaRef.current) {
      let atPosition = -1;
      for (let i = cursorPosition - 1; i >= 0; i--) {
        if (prompt[i] === '@') {
          atPosition = i;
          break;
        }
        if (prompt[i] === ' ' || prompt[i] === '\n') break;
      }
      if (atPosition === -1) return;
      const textarea = textareaRef.current;
      const beforeAt = prompt.substring(0, atPosition);
      const afterCursor = prompt.substring(cursorPosition);
      const newPrompt = `${beforeAt}@${relativePath} ${afterCursor}`;
      setPrompt(newPrompt);
      setShowFilePicker(false);
      setFilePickerQuery("");
      setTimeout(() => {
        textarea.focus();
        textarea.setSelectionRange(beforeAt.length + relativePath.length + 2, beforeAt.length + relativePath.length + 2);
      }, 0);
    }
  };

  const handleFilePickerClose = () => {
    setShowFilePicker(false);
    setFilePickerQuery("");
    setTimeout(() => {
      if (!isExpanded && editableRef.current) editableRef.current.focus();
      else textareaRef.current?.focus();
    }, 0);
  };

  const handleAgentSelect = (agent: Agent) => {
    const displayName = agent.nickname || agent.name;
    const id = agent.project_agent_id ?? "";

    if (!isExpanded && editableRef.current) {
      const el = editableRef.current;
      el.focus();
      const sel = window.getSelection();
      const saved = savedSelectionRangeRef.current;
      if (sel && saved && el.contains(saved.startContainer)) {
        sel.removeAllRanges();
        sel.addRange(saved);
        savedSelectionRangeRef.current = null;
      }
      insertMentionSpanAtSelection(el, id, displayName);
      const serialized = serializeContentEditable(el);
      lastSerializedFromEditableRef.current = serialized;
      skipNextSyncRef.current = true;
      setPrompt(serialized);
      setShowAgentPicker(false);
      setAgentPickerQuery("");
      setTimeout(() => el.focus(), 0);
      return;
    }

    const textarea = expandedTextareaRef.current;
    if (!textarea) return;
    let atPosition = -1;
    for (let i = cursorPosition - 1; i >= 0; i--) {
      if (prompt[i] === '@') {
        atPosition = i;
        break;
      }
      if (prompt[i] === ' ' || prompt[i] === '\n') break;
    }
    if (atPosition === -1) {
      console.error('[FloatingPromptInput] @ position not found');
      return;
    }
    const beforeAt = prompt.substring(0, atPosition);
    const afterCursor = prompt.substring(cursorPosition);
    const mention =
      agent.project_agent_id != null
        ? `@[${agent.project_agent_id}]${displayName}`
        : `@${displayName}`;
    const newPrompt = `${beforeAt}${mention} ${afterCursor}`;
    setPrompt(newPrompt);
    setShowAgentPicker(false);
    setAgentPickerQuery("");
    setTimeout(() => {
      textarea.focus();
      textarea.setSelectionRange(beforeAt.length + mention.length + 1, beforeAt.length + mention.length + 1);
    }, 0);
  };

  const handleAgentPickerClose = () => {
    setShowAgentPicker(false);
    setAgentPickerQuery("");
    setTimeout(() => {
      if (!isExpanded && editableRef.current) editableRef.current.focus();
      else textareaRef.current?.focus();
    }, 0);
  };

  const handleSlashCommandSelect = (command: SlashCommand) => {
    if (!isExpanded && editableRef.current) {
      const el = editableRef.current;
      const serialized = serializeContentEditable(el);
      const offset = getCursorOffsetInSerialized(el);
      let slashPosition = -1;
      for (let i = offset - 1; i >= 0; i--) {
        if (serialized[i] === '/') {
          slashPosition = i;
          break;
        }
        if (/[\s\n]/.test(serialized[i])) break;
      }
      if (slashPosition === -1) {
        setShowSlashCommandPicker(false);
        return;
      }
      const beforeSlash = serialized.slice(0, slashPosition);
      const afterCursor = serialized.slice(offset);
      const newPrompt = command.accepts_arguments
        ? `${beforeSlash}${command.full_command} `
        : `${beforeSlash}${command.full_command} ${afterCursor}`;
      setPrompt(newPrompt);
      setShowSlashCommandPicker(false);
      setSlashCommandQuery("");
      setTimeout(() => editableRef.current?.focus(), 0);
      return;
    }

    const textarea = expandedTextareaRef.current;
    if (!textarea) return;
    let slashPosition = -1;
    for (let i = cursorPosition - 1; i >= 0; i--) {
      if (prompt[i] === '/') {
        slashPosition = i;
        break;
      }
      if (prompt[i] === ' ' || prompt[i] === '\n') break;
    }
    if (slashPosition === -1) return;
    const beforeSlash = prompt.substring(0, slashPosition);
    const afterCursor = prompt.substring(cursorPosition);
    const newPrompt = command.accepts_arguments
      ? `${beforeSlash}${command.full_command} `
      : `${beforeSlash}${command.full_command} ${afterCursor}`;
    setPrompt(newPrompt);
    setShowSlashCommandPicker(false);
    setSlashCommandQuery("");
    const newCursorPos = beforeSlash.length + command.full_command.length + 1;
    setTimeout(() => {
      textarea.focus();
      textarea.setSelectionRange(newCursorPos, newCursorPos);
    }, 0);
  };

  const handleSlashCommandPickerClose = () => {
    setShowSlashCommandPicker(false);
    setSlashCommandQuery("");
    setTimeout(() => {
      if (!isExpanded && editableRef.current) editableRef.current.focus();
      else expandedTextareaRef.current?.focus();
    }, 0);
  };

  const handleCompositionStart = () => {
    isIMEComposingRef.current = true;
  };

  const handleCompositionEnd = () => {
    setTimeout(() => {
      isIMEComposingRef.current = false;
    }, 0);
  };

  const isIMEInteraction = (event?: React.KeyboardEvent) => {
    if (isIMEComposingRef.current) {
      return true;
    }

    if (!event) {
      return false;
    }

    const nativeEvent = event.nativeEvent;

    if (nativeEvent.isComposing) {
      return true;
    }

    const key = nativeEvent.key;
    if (key === 'Process' || key === 'Unidentified') {
      return true;
    }

    const keyboardEvent = nativeEvent as unknown as KeyboardEvent;
    const keyCode = keyboardEvent.keyCode ?? (keyboardEvent as unknown as { which?: number }).which;
    if (keyCode === 229) {
      return true;
    }

    return false;
  };

  // Match @name or @[project_agent_id]displayName (so onSendToAgent is used when either form is present)
  const AT_MENTION_REGEX = /@(\w+|\[[^\]]+\][^\s@]*)/;

  const handleSend = async () => {
    if (isIMEInteraction()) {
      return;
    }

    const sourcePrompt =
      !isExpanded && editableRef.current
        ? serializeContentEditable(editableRef.current)
        : prompt;
    if (sourcePrompt.trim() && !disabled) {
      let finalPrompt = sourcePrompt.trim();

      // Check if prompt contains @ mention and onSendToAgent is provided
      if (onSendToAgent && AT_MENTION_REGEX.test(finalPrompt)) {
        // Send to agent via @ mention
        try {
          await onSendToAgent(finalPrompt);
        } catch (error) {
          console.error('[FloatingPromptInput] Failed to send to agent:', error);
          // Fall through to normal send
        }
        setPrompt("");
        setEmbeddedImages([]);
        // Height is now controlled by h-full, no need to reset
        return;
      }

      // Append thinking phrase if not auto mode
      const thinkingMode = THINKING_MODES.find(m => m.id === selectedThinkingMode);
      if (thinkingMode && thinkingMode.phrase) {
        finalPrompt = `${finalPrompt}.\n\n${thinkingMode.phrase}.`;
      }

      onSend(finalPrompt, selectedModel);
      setPrompt("");
      setEmbeddedImages([]);
      // Height is controlled by h-full, no reset needed
    }
  };

  const handleKeyDown = async (e: React.KeyboardEvent) => {
    if (showAgentPicker && e.key === 'Escape') {
      e.preventDefault();
      setShowAgentPicker(false);
      setAgentPickerQuery("");
      return;
    }

    if (showFilePicker && e.key === 'Escape') {
      e.preventDefault();
      setShowFilePicker(false);
      setFilePickerQuery("");
      return;
    }

    if (showSlashCommandPicker && e.key === 'Escape') {
      e.preventDefault();
      setShowSlashCommandPicker(false);
      setSlashCommandQuery("");
      return;
    }

    // Add keyboard shortcut for expanding
    if (e.key === 'e' && (e.ctrlKey || e.metaKey) && e.shiftKey) {
      e.preventDefault();
      setIsExpanded(true);
      return;
    }

    if (
      e.key === "Enter" &&
      !e.shiftKey &&
      !isExpanded &&
      !showFilePicker &&
      !showSlashCommandPicker
    ) {
      if (isIMEInteraction(e)) {
        return;
      }
      e.preventDefault();
      await handleSend();
    }
  };

  const handlePaste = async (e: React.ClipboardEvent) => {
    const items = e.clipboardData?.items;
    if (!items) return;

    for (const item of items) {
      if (item.type.startsWith('image/')) {
        e.preventDefault();
        
        // Get the image blob
        const blob = item.getAsFile();
        if (!blob) continue;

        try {
          // Convert blob to base64
          const reader = new FileReader();
          reader.onload = () => {
            const base64Data = reader.result as string;
            
            // Add the base64 data URL directly to the prompt
            setPrompt(currentPrompt => {
              const base =
                !isExpanded && editableRef.current
                  ? serializeContentEditable(editableRef.current)
                  : currentPrompt;
              const mention = `@"${base64Data}"`;
              const newPrompt = base + (base.endsWith(' ') || base === '' ? '' : ' ') + mention + ' ';
              
              setTimeout(() => {
                if (isExpanded) {
                  const t = expandedTextareaRef.current;
                  t?.focus();
                  t?.setSelectionRange(newPrompt.length, newPrompt.length);
                } else {
                  editableRef.current?.focus();
                }
              }, 0);

              return newPrompt;
            });
          };
          
          reader.readAsDataURL(blob);
        } catch (error) {
          console.error('Failed to paste image:', error);
        }
      }
    }
  };

  // Browser drag and drop handlers - just prevent default behavior
  // Actual file handling is done via Tauri's window-level drag-drop events
  const handleDrag = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    // Visual feedback is handled by Tauri events
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    e.stopPropagation();
    // File processing is handled by Tauri's onDragDropEvent
  };

  const handleRemoveImage = (index: number) => {
    // Remove the corresponding @mention from the prompt
    const imagePath = embeddedImages[index];
    
    // For data URLs, we need to handle them specially since they're always quoted
    if (imagePath.startsWith('data:')) {
      // Simply remove the exact quoted data URL
      const quotedPath = `@"${imagePath}"`;
      const newPrompt = prompt.replace(quotedPath, '').trim();
      setPrompt(newPrompt);
      return;
    }
    
    // For file paths, use the original logic
    const escapedPath = imagePath.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const escapedRelativePath = imagePath.replace(projectPath + '/', '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    
    // Create patterns for both quoted and unquoted mentions
    const patterns = [
      // Quoted full path
      new RegExp(`@"${escapedPath}"\\s?`, 'g'),
      // Unquoted full path
      new RegExp(`@${escapedPath}\\s?`, 'g'),
      // Quoted relative path
      new RegExp(`@"${escapedRelativePath}"\\s?`, 'g'),
      // Unquoted relative path
      new RegExp(`@${escapedRelativePath}\\s?`, 'g')
    ];

    let newPrompt = prompt;
    for (const pattern of patterns) {
      newPrompt = newPrompt.replace(pattern, '');
    }

    setPrompt(newPrompt.trim());
  };

  const selectedModelData = MODELS.find(m => m.id === selectedModel) || MODELS[0];

  return (
    <>
      {/* Expanded Modal */}
      <AnimatePresence>
        {isExpanded && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-background/80 backdrop-blur-sm"
            onClick={() => setIsExpanded(false)}
          >
            <motion.div
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -8 }}
              transition={{ duration: 0.15 }}
              className="bg-background border border-border rounded-lg shadow-lg w-full max-w-2xl p-4 space-y-4"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="flex items-center justify-between">
                <h3 className="text-sm font-medium">Compose your prompt</h3>
                <TooltipSimple content="Minimize" side="bottom">
                  <motion.div
                    whileTap={{ scale: 0.97 }}
                    transition={{ duration: 0.15 }}
                  >
                    <Button
                      variant="ghost"
                      size="icon"
                      onClick={() => setIsExpanded(false)}
                      className="h-8 w-8"
                    >
                      <Minimize2 className="h-4 w-4" />
                    </Button>
                  </motion.div>
                </TooltipSimple>
              </div>

              {/* Image previews in expanded mode */}
              {embeddedImages.length > 0 && (
                <ImagePreview
                  images={embeddedImages}
                  onRemove={handleRemoveImage}
                  className="border-t border-border pt-2"
                />
              )}

              <Textarea
                ref={expandedTextareaRef}
                value={prompt}
                onChange={handleTextChange}
                onCompositionStart={handleCompositionStart}
                onCompositionEnd={handleCompositionEnd}
                onPaste={handlePaste}
                placeholder="Type your message..."
                className="min-h-[200px] resize-none"
                disabled={disabled}
                onDragEnter={handleDrag}
                onDragLeave={handleDrag}
                onDragOver={handleDrag}
                onDrop={handleDrop}
              />

              <div className="flex items-center justify-between">
                <div className="flex items-center gap-4">
                  <div className="flex items-center gap-2">
                    <span className="text-xs text-muted-foreground">Model:</span>
                    <Popover
                      trigger={
                        <Button
                          variant="outline"
                          size="sm"
                          onClick={() => setModelPickerOpen(!modelPickerOpen)}
                          className="gap-2"
                        >
                          <span className={selectedModelData.color}>
                            {selectedModelData.icon}
                          </span>
                          {selectedModelData.name}
                        </Button>
                      }
                      content={
                        <div className="w-[300px] p-1">
                          {MODELS.map((model) => (
                            <button
                              key={model.id}
                              onClick={() => {
                                setSelectedModel(model.id);
                                setModelPickerOpen(false);
                              }}
                              className={cn(
                                "w-full flex items-start gap-3 p-3 rounded-md transition-colors text-left",
                                "hover:bg-accent",
                                selectedModel === model.id && "bg-accent"
                              )}
                            >
                              <div className="mt-0.5">
                                <span className={model.color}>
                                  {model.icon}
                                </span>
                              </div>
                              <div className="flex-1 space-y-1">
                                <div className="font-medium text-sm">{model.name}</div>
                                <div className="text-xs text-muted-foreground">
                                  {model.description}
                                </div>
                              </div>
                            </button>
                          ))}
                        </div>
                      }
                      open={modelPickerOpen}
                      onOpenChange={setModelPickerOpen}
                      align="start"
                      side="top"
                    />
                  </div>

                  <div className="flex items-center gap-2">
                    <span className="text-xs text-muted-foreground">Thinking:</span>
                    <Popover
                      trigger={
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <Button
                              variant="outline"
                                size="sm"
                                onClick={() => setThinkingModePickerOpen(!thinkingModePickerOpen)}
                                className="gap-2"
                              >
                                <span className={THINKING_MODES.find(m => m.id === selectedThinkingMode)?.color}>
                                  {THINKING_MODES.find(m => m.id === selectedThinkingMode)?.icon}
                                </span>
                                <ThinkingModeIndicator 
                                  level={THINKING_MODES.find(m => m.id === selectedThinkingMode)?.level || 0} 
                                />
                              </Button>
                            </TooltipTrigger>
                            <TooltipContent>
                              <p className="font-medium">{THINKING_MODES.find(m => m.id === selectedThinkingMode)?.name || "Auto"}</p>
                              <p className="text-xs text-muted-foreground">{THINKING_MODES.find(m => m.id === selectedThinkingMode)?.description}</p>
                            </TooltipContent>
                          </Tooltip>
                      }
                      content={
                        <div className="w-[280px] p-1">
                          {THINKING_MODES.map((mode) => (
                            <button
                              key={mode.id}
                              onClick={() => {
                                setSelectedThinkingMode(mode.id);
                                setThinkingModePickerOpen(false);
                              }}
                              className={cn(
                                "w-full flex items-start gap-3 p-3 rounded-md transition-colors text-left",
                                "hover:bg-accent",
                                selectedThinkingMode === mode.id && "bg-accent"
                              )}
                            >
                              <span className={cn("mt-0.5", mode.color)}>
                                {mode.icon}
                              </span>
                              <div className="flex-1 space-y-1">
                                <div className="font-medium text-sm">
                                  {mode.name}
                                </div>
                                <div className="text-xs text-muted-foreground">
                                  {mode.description}
                                </div>
                              </div>
                              <ThinkingModeIndicator level={mode.level} />
                            </button>
                          ))}
                        </div>
                      }
                      open={thinkingModePickerOpen}
                      onOpenChange={setThinkingModePickerOpen}
                      align="start"
                      side="top"
                    />
                  </div>
                </div>

                <TooltipSimple content="Send message" side="top">
                  <motion.div
                    whileTap={{ scale: 0.97 }}
                    transition={{ duration: 0.15 }}
                  >
                    <Button
                      onClick={() => handleSend()}
                      disabled={!prompt.trim() || disabled}
                      size="default"
                      className="min-w-[60px]"
                    >
                      {isLoading ? (
                        <div className="rotating-symbol text-primary-foreground" />
                      ) : (
                        <Send className="h-4 w-4" />
                      )}
                    </Button>
                  </motion.div>
                </TooltipSimple>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Fixed Position Input Bar */}
      <div
        className={cn(
          "bottom-0 left-0 right-0 z-40 backdrop-blur-sm border-t h-full",
          dragActive && "ring-2 ring-primary ring-offset-2",
          className
        )}
        onDragEnter={handleDrag}
        onDragLeave={handleDrag}
        onDragOver={handleDrag}
        onDrop={handleDrop}
      >
        <div className="container mx-auto h-full">
          {/* Image previews */}
          {embeddedImages.length > 0 && (
            <ImagePreview
              images={embeddedImages}
              onRemove={handleRemoveImage}
              className="border-b border-border"
            />
          )}

          <div className="p-3 h-full">
            <div className="flex items-end gap-2 h-full">
              {/* Model & Thinking Mode Selectors - Left side, fixed at bottom */}
              <div className="flex items-center gap-1 shrink-0 mb-1 hidden">
                <Popover
                  trigger={
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <motion.div
                          whileTap={{ scale: 0.97 }}
                            transition={{ duration: 0.15 }}
                          >
                            <Button
                              variant="ghost"
                              size="sm"
                              disabled={disabled}
                              className="h-9 px-2 hover:bg-accent/50 gap-1"
                            >
                              <span className={selectedModelData.color}>
                                {selectedModelData.icon}
                              </span>
                              <span className="text-[10px] font-bold opacity-70">
                                {selectedModelData.shortName}
                              </span>
                              <ChevronUp className="h-3 w-3 ml-0.5 opacity-50" />
                            </Button>
                          </motion.div>
                        </TooltipTrigger>
                        <TooltipContent side="top">
                          <p className="text-xs font-medium">{selectedModelData.name}</p>
                          <p className="text-xs text-muted-foreground">{selectedModelData.description}</p>
                        </TooltipContent>
                      </Tooltip>
                  }
                content={
                  <div className="w-[300px] p-1">
                    {MODELS.map((model) => (
                      <button
                        key={model.id}
                        onClick={() => {
                          setSelectedModel(model.id);
                          setModelPickerOpen(false);
                        }}
                        className={cn(
                          "w-full flex items-start gap-3 p-3 rounded-md transition-colors text-left",
                          "hover:bg-accent",
                          selectedModel === model.id && "bg-accent"
                        )}
                      >
                        <div className="mt-0.5">
                          <span className={model.color}>
                            {model.icon}
                          </span>
                        </div>
                        <div className="flex-1 space-y-1">
                          <div className="font-medium text-sm">{model.name}</div>
                          <div className="text-xs text-muted-foreground">
                            {model.description}
                          </div>
                        </div>
                      </button>
                    ))}
                  </div>
                }
                open={modelPickerOpen}
                onOpenChange={setModelPickerOpen}
                align="start"
                side="top"
              />

                <Popover
                  trigger={
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <motion.div
                          whileTap={{ scale: 0.97 }}
                            transition={{ duration: 0.15 }}
                          >
                            <Button
                              variant="ghost"
                              size="sm"
                              disabled={disabled}
                              className="h-9 px-2 hover:bg-accent/50 gap-1"
                            >
                              <span className={THINKING_MODES.find(m => m.id === selectedThinkingMode)?.color}>
                                {THINKING_MODES.find(m => m.id === selectedThinkingMode)?.icon}
                              </span>
                              <span className="text-[10px] font-semibold opacity-70">
                                {THINKING_MODES.find(m => m.id === selectedThinkingMode)?.shortName}
                              </span>
                              <ChevronUp className="h-3 w-3 ml-0.5 opacity-50" />
                            </Button>
                          </motion.div>
                        </TooltipTrigger>
                        <TooltipContent side="top">
                          <p className="text-xs font-medium">Thinking: {THINKING_MODES.find(m => m.id === selectedThinkingMode)?.name || "Auto"}</p>
                          <p className="text-xs text-muted-foreground">{THINKING_MODES.find(m => m.id === selectedThinkingMode)?.description}</p>
                        </TooltipContent>
                      </Tooltip>
                  }
                content={
                  <div className="w-[280px] p-1">
                    {THINKING_MODES.map((mode) => (
                      <button
                        key={mode.id}
                        onClick={() => {
                          setSelectedThinkingMode(mode.id);
                          setThinkingModePickerOpen(false);
                        }}
                        className={cn(
                          "w-full flex items-start gap-3 p-3 rounded-md transition-colors text-left",
                          "hover:bg-accent",
                          selectedThinkingMode === mode.id && "bg-accent"
                        )}
                      >
                        <span className={cn("mt-0.5", mode.color)}>
                          {mode.icon}
                        </span>
                        <div className="flex-1 space-y-1">
                          <div className="font-medium text-sm">
                            {mode.name}
                          </div>
                          <div className="text-xs text-muted-foreground">
                            {mode.description}
                          </div>
                        </div>
                        <ThinkingModeIndicator level={mode.level} />
                      </button>
                    ))}
                  </div>
                }
                open={thinkingModePickerOpen}
                onOpenChange={setThinkingModePickerOpen}
                align="start"
                side="top"
              />

              </div>

              {/* Prompt Input - Center：主输入区用 contenteditable，@ 显示为 span 无长空白；展开栏仍用 Textarea */}
              <div className="flex-1 relative h-full">
                {prompt.trim() === "" && (
                  <div
                    aria-hidden
                    className="absolute inset-0 pl-3 py-2.5 pr-20 pointer-events-none text-sm leading-normal text-muted-foreground"
                  >
                    {dragActive
                      ? "Drop images here..."
                      : projectId
                        ? "Message Claude (@ for members, / for commands)..."
                        : "Message Claude (@ for files, / for commands)..."
                    }
                  </div>
                )}
                <div
                  ref={editableRef}
                  contentEditable={!disabled}
                  suppressContentEditableWarning
                  onInput={handleEditableInput}
                  onKeyDown={handleKeyDown}
                  onPaste={handlePaste}
                  onCompositionStart={handleCompositionStart}
                  onCompositionEnd={handleCompositionEnd}
                  onDragEnter={handleDrag}
                  onDragLeave={handleDrag}
                  onDragOver={handleDrag}
                  onDrop={handleDrop}
                  className={cn(
                    "relative z-10 min-h-[2.5rem] pr-20 pl-3 py-2.5 overflow-y-auto whitespace-pre-wrap break-words text-sm leading-normal text-foreground outline-none [&:empty]:before:content-[attr(data-placeholder)] [&:empty]:before:text-muted-foreground",
                    "transition-all duration-150 h-full border-none rounded-md",
                    dragActive && "ring-1 ring-primary"
                  )}
                  data-placeholder={
                    dragActive
                      ? "Drop images here..."
                      : projectId
                        ? "Message Claude (@ for members, / for commands)..."
                        : "Message Claude (@ for files, / for commands)..."
                  }
                />

                {/* Action buttons inside input - fixed at bottom right */}
                <div className="absolute right-1.5 bottom-1.5 flex items-center gap-0.5">
                  <TooltipSimple content="Expand (Ctrl+Shift+E)" side="top">
                    <motion.div
                      whileTap={{ scale: 0.97 }}
                      transition={{ duration: 0.15 }}
                    >
                      <Button
                        variant="ghost"
                        size="icon"
                        onClick={() => setIsExpanded(true)}
                        disabled={disabled}
                        className="h-8 w-8 hover:bg-accent/50 transition-colors"
                      >
                        <Maximize2 className="h-3.5 w-3.5" />
                      </Button>
                    </motion.div>
                  </TooltipSimple>

                  <TooltipSimple content={isLoading ? "Stop generation" : "Send message (Enter)"} side="top">
                    <motion.div
                      whileTap={{ scale: 0.97 }}
                      transition={{ duration: 0.15 }}
                    >
                      <Button
                        onClick={() => isLoading ? onCancel?.() : handleSend()}
                        disabled={isLoading ? false : (!prompt.trim() || disabled)}
                        variant={isLoading ? "destructive" : prompt.trim() ? "default" : "ghost"}
                        size="icon"
                        className={cn(
                          "h-8 w-8 transition-all",
                          prompt.trim() && !isLoading && "shadow-sm"
                        )}
                      >
                        {isLoading ? (
                          <Square className="h-4 w-4" />
                        ) : (
                          <Send className="h-4 w-4" />
                        )}
                      </Button>
                    </motion.div>
                  </TooltipSimple>
                </div>

                {/* File Picker */}
                <AnimatePresence>
                  {showFilePicker && projectPath && projectPath.trim() && (
                    <FilePicker
                      basePath={projectPath.trim()}
                      onSelect={handleFileSelect}
                      onClose={handleFilePickerClose}
                      initialQuery={filePickerQuery}
                    />
                  )}
                </AnimatePresence>

                {/* Agent Picker for @ mentions */}
                <AnimatePresence>
                  {showAgentPicker && projectId && projectId.trim() && (
                    <AgentPicker
                      projectId={projectId.trim()}
                      onSelect={handleAgentSelect}
                      onClose={handleAgentPickerClose}
                      initialQuery={agentPickerQuery}
                    />
                  )}
                </AnimatePresence>

                {/* Slash Command Picker */}
                <AnimatePresence>
                  {showSlashCommandPicker && (
                    <SlashCommandPicker
                      projectPath={projectPath}
                      onSelect={handleSlashCommandSelect}
                      onClose={handleSlashCommandPickerClose}
                      initialQuery={slashCommandQuery}
                    />
                  )}
                </AnimatePresence>
              </div>

              {/* Extra menu items - Right side, fixed at bottom */}
              {extraMenuItems && (
                <div className="flex items-center gap-0.5 shrink-0 mb-1">
                  {extraMenuItems}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </>
  );
};

export const FloatingPromptInput = React.forwardRef<
  FloatingPromptInputRef,
  FloatingPromptInputProps
>(FloatingPromptInputInner);

FloatingPromptInput.displayName = 'FloatingPromptInput';
