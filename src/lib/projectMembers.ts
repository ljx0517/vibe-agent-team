import { api, type Agent, type MemberProcessStatus } from '@/lib/api';

export interface ProjectMemberRecord {
  id: string;
  projectAgentId?: string;
  name: string;
  avatar?: string;
  color?: string;
  role_type?: string;
  git_repo?: string;
  git_branch?: string;
  work_dir?: string;
  status?: MemberProcessStatus['status'];
}

export type TeammateAddedRefreshReason =
  | 'matched-project'
  | 'missing-selected-project'
  | 'missing-event-project-id'
  | 'different-project';

export interface TeammateAddedRefreshDecision {
  shouldRefresh: boolean;
  reason: TeammateAddedRefreshReason;
}

type ProjectAgentRecord = Pick<
  Agent,
  | 'id'
  | 'name'
  | 'icon'
  | 'color'
  | 'nickname'
  | 'role_type'
  | 'project_agent_id'
  | 'git_repo'
  | 'git_branch'
  | 'work_dir'
>;

function toOptionalString(value: string | null | undefined): string | undefined {
  return value ?? undefined;
}

export function mapProjectAgentsToMembers(agents: ProjectAgentRecord[]): ProjectMemberRecord[] {
  return agents.map((agent) => ({
    id: agent.id || '',
    projectAgentId: toOptionalString(agent.project_agent_id),
    name: agent.nickname || agent.name,
    avatar: agent.icon || undefined,
    color: toOptionalString(agent.color),
    role_type: agent.role_type,
    git_repo: toOptionalString(agent.git_repo),
    git_branch: toOptionalString(agent.git_branch),
    work_dir: toOptionalString(agent.work_dir),
  }));
}

export function mergeProjectMemberStatuses<T extends ProjectMemberRecord>(
  members: T[],
  statuses: MemberProcessStatus[],
): T[] {
  const statusByProjectAgentId = new Map(
    statuses.map((status) => [status.project_agent_id, status.status] as const),
  );

  return members.map((member) => ({
    ...member,
    status: member.projectAgentId
      ? statusByProjectAgentId.get(member.projectAgentId) ?? member.status
      : member.status,
  }));
}

export async function loadProjectMembers(
  projectId: string,
  listProjectAgents: (projectId: string) => Promise<ProjectAgentRecord[]> = api.listProjectAgents,
  getProjectMemberStatuses: (
    projectId: string,
  ) => Promise<MemberProcessStatus[]> = api.getProjectMemberStatuses,
): Promise<ProjectMemberRecord[]> {
  console.log('[ProjectMembers] Loading project members...', { projectId });
  const members = mapProjectAgentsToMembers(await listProjectAgents(projectId));
  console.log('[ProjectMembers] Loaded project members from listProjectAgents', {
    projectId,
    memberCount: members.length,
    memberNames: members.map((member) => member.name),
  });

  try {
    const statuses = await getProjectMemberStatuses(projectId);
    const mergedMembers = mergeProjectMemberStatuses(members, statuses);
    console.log('[ProjectMembers] Merged project member statuses', {
      projectId,
      statusCount: statuses.length,
      statuses,
    });
    return mergedMembers;
  } catch (error) {
    console.error('[ProjectMembers] Failed to fetch member statuses:', error);
    return members;
  }
}

export function getTeammateAddedRefreshDecision(
  selectedProjectId: string | null | undefined,
  payload?: { project_id?: string | null },
): TeammateAddedRefreshDecision {
  if (!selectedProjectId) {
    return { shouldRefresh: false, reason: 'missing-selected-project' };
  }
  if (!payload?.project_id) {
    return { shouldRefresh: false, reason: 'missing-event-project-id' };
  }
  if (payload.project_id !== selectedProjectId) {
    return { shouldRefresh: false, reason: 'different-project' };
  }
  return { shouldRefresh: true, reason: 'matched-project' };
}

export function shouldRefreshMembersForTeammateAdded(
  selectedProjectId: string | null | undefined,
  payload?: { project_id?: string | null },
): boolean {
  return getTeammateAddedRefreshDecision(selectedProjectId, payload).shouldRefresh;
}
