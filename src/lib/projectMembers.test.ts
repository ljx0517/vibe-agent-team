import { describe, expect, test } from 'bun:test';
import {
  getTeammateAddedRefreshDecision,
  loadProjectMembers,
  mergeProjectMemberStatuses,
  shouldRefreshMembersForTeammateAdded,
} from '@/lib/projectMembers';

describe('project members helpers', () => {
  test('refreshes members when teammate-added belongs to selected project', () => {
    expect(
      shouldRefreshMembersForTeammateAdded('project-1', { project_id: 'project-1' }),
    ).toBe(true);
    expect(
      shouldRefreshMembersForTeammateAdded('project-1', { project_id: 'project-2' }),
    ).toBe(false);
    expect(shouldRefreshMembersForTeammateAdded('project-1', undefined)).toBe(false);
  });

  test('explains teammate-added refresh decisions for logging', () => {
    expect(getTeammateAddedRefreshDecision(undefined, { project_id: 'project-1' })).toEqual({
      shouldRefresh: false,
      reason: 'missing-selected-project',
    });
    expect(getTeammateAddedRefreshDecision('project-1', undefined)).toEqual({
      shouldRefresh: false,
      reason: 'missing-event-project-id',
    });
    expect(getTeammateAddedRefreshDecision('project-1', { project_id: 'project-2' })).toEqual({
      shouldRefresh: false,
      reason: 'different-project',
    });
    expect(getTeammateAddedRefreshDecision('project-1', { project_id: 'project-1' })).toEqual({
      shouldRefresh: true,
      reason: 'matched-project',
    });
  });

  test('merges running status by project agent id', () => {
    const merged = mergeProjectMemberStatuses(
      [
        {
          id: 'agent-1',
          projectAgentId: 'pa-1',
          name: 'Lily',
          role_type: 'teammate:desktop',
        },
        {
          id: 'agent-2',
          projectAgentId: 'pa-2',
          name: 'Pearl',
          role_type: 'teammate:uiux',
        },
      ],
      [
        { project_agent_id: 'pa-2', status: 'running' },
      ],
    );

    expect(merged).toEqual([
      {
        id: 'agent-1',
        projectAgentId: 'pa-1',
        name: 'Lily',
        role_type: 'teammate:desktop',
        status: undefined,
      },
      {
        id: 'agent-2',
        projectAgentId: 'pa-2',
        name: 'Pearl',
        role_type: 'teammate:uiux',
        status: 'running',
      },
    ]);
  });

  test('loads members and falls back gracefully when status lookup fails', async () => {
    const originalConsoleLog = console.log;
    const originalConsoleError = console.error;
    console.log = () => {};
    console.error = () => {};

    try {
      const members = await loadProjectMembers(
        'project-1',
        async () => [
          {
            id: 'agent-1',
            name: 'Lily',
            icon: 'bot',
            color: '#123456',
            nickname: '莉莉',
            role_type: 'teammate:desktop',
            project_agent_id: 'pa-1',
            git_repo: null,
            git_branch: null,
            work_dir: null,
            created_at: '',
            updated_at: '',
            system_prompt: '',
            model: 'sonnet',
            agent_type: 'general-purpose',
            enable_file_read: true,
            enable_file_write: true,
            enable_network: false,
          },
        ],
        async () => {
          throw new Error('status unavailable');
        },
      );

      expect(members).toEqual([
        {
          id: 'agent-1',
          projectAgentId: 'pa-1',
          name: '莉莉',
          avatar: 'bot',
          color: '#123456',
          role_type: 'teammate:desktop',
          git_repo: undefined,
          git_branch: undefined,
          work_dir: undefined,
        },
      ]);
    } finally {
      console.log = originalConsoleLog;
      console.error = originalConsoleError;
    }
  });
});
