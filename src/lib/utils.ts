import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";

/**
 * Combines multiple class values into a single string using clsx and tailwind-merge.
 * This utility function helps manage dynamic class names and prevents Tailwind CSS conflicts.
 * 
 * @param inputs - Array of class values that can be strings, objects, arrays, etc.
 * @returns A merged string of class names with Tailwind conflicts resolved
 * 
 * @example
 * cn("px-2 py-1", condition && "bg-blue-500", { "text-white": isActive })
 * // Returns: "px-2 py-1 bg-blue-500 text-white" (when condition and isActive are true)
 */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** Canonical role type definitions — must stay in sync with src-tauri/src/commands/templates/role-prompts/ */
export const ROLE_TYPE_OPTIONS = [
  { value: "teamlead", label: "Team Lead",                  labelZh: "技术架构师" },
  { value: "pm",       label: "Product Manager",            labelZh: "产品经理" },
  { value: "frontend", label: "Web Frontend Developer",     labelZh: "Web 前端" },
  { value: "desktop",  label: "Desktop Developer",          labelZh: "桌面端开发" },
  { value: "mobile",   label: "Mobile Developer",           labelZh: "移动端开发" },
  { value: "backend",  label: "Backend Developer",          labelZh: "后端开发" },
  { value: "qa",       label: "QA Engineer",                labelZh: "测试工程师" },
  { value: "uiux",     label: "UI/UX Designer",             labelZh: "设计师" },
  { value: "teammate", label: "Teammate",                   labelZh: "通用成员" },
] as const;

export type RoleTypeValue = (typeof ROLE_TYPE_OPTIONS)[number]["value"];

/** Returns a human-readable label for a role_type value. Falls back to the raw value if unknown. */
export function getRoleLabel(roleType: string | null | undefined, lang: "en" | "zh" = "en"): string {
  const found = ROLE_TYPE_OPTIONS.find((r) => r.value === roleType);
  if (!found) return roleType || "Teammate";
  return lang === "zh" ? found.labelZh : found.label;
}