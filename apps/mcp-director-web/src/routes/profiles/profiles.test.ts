import { render, screen, waitFor, fireEvent, within } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import ProfilesPage from './+page.svelte';
import * as api from '$lib/api';

vi.mock('$lib/api', () => ({
    getConfig: vi.fn(),
    updateConfig: vi.fn()
}));

const baseConfig = {
    version: '1.0',
    settings: {
        log_level: 'info',
        namespace_strategy: 'prefix',
        default_project: null,
        http: { enabled: true, port: 3000 },
        stdio: { enabled: false },
        web: { enabled: true, port: 5173 }
    },
    servers: {},
    projects: {},
    profiles: {}
};

const configWithProfiles = (profiles, projects = {}) => ({
    ...baseConfig,
    projects,
    profiles
});

describe('Profiles Page', () => {
    beforeEach(() => {
        vi.clearAllMocks();
        global.confirm = vi.fn(() => true);
    });

    it('loads and displays profiles', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProfiles({
                'prof-1': {
                    tools_whitelist: ['*'],
                    tools_blacklist: [],
                    log_requests: false,
                    rate_limit: null,
                    auth: null,
                    allowed_projects: [],
                    allow_all_servers: true
                },
                'prof-2': {
                    tools_whitelist: ['srv/*'],
                    tools_blacklist: ['srv/delete'],
                    log_requests: true,
                    rate_limit: null,
                    auth: { enabled: true, token: 'token-2' },
                    allowed_projects: ['proj-1'],
                    allow_all_servers: false
                }
            })
        });

        render(ProfilesPage);

        await waitFor(() => {
            expect(screen.getByText('prof-1')).toBeInTheDocument();
            expect(screen.getByText('prof-2')).toBeInTheDocument();
        });
    });

    it('creates a new profile', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProfiles({}, { 'proj-1': { servers: [] }, 'proj-2': { servers: [] } })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProfilesPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading profiles...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. read-only-user');
        const whitelistInput = screen.getByPlaceholderText('*, filesystem/*');
        const blacklistInput = screen.getByPlaceholderText('github/*');
        const rateInput = screen.getByPlaceholderText('e.g. 60');
        const logCheckbox = screen.getByLabelText('Log requests');
        const authCheckbox = screen.getByLabelText('Require token');
        const createButton = screen.getByText('Create Profile');
        const allowAllCheckbox = screen.getByLabelText('Access all MCP servers');

        await fireEvent.input(nameInput, { target: { value: 'new-prof' } });
        await fireEvent.input(whitelistInput, { target: { value: 'srv1/*, srv2/read' } });
        await fireEvent.input(blacklistInput, { target: { value: 'srv2/write' } });
        await fireEvent.input(rateInput, { target: { value: '120' } });
        await fireEvent.click(logCheckbox);
        await fireEvent.click(authCheckbox);
        const tokenInput = screen.getByLabelText('Profile token');
        await fireEvent.input(tokenInput, { target: { value: 'secret-token' } });
        await fireEvent.click(allowAllCheckbox);
        const projectCheckbox = screen.getByLabelText('proj-1');
        await fireEvent.click(projectCheckbox);

        await fireEvent.click(createButton);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.profiles['new-prof']).toEqual({
            tools_whitelist: ['srv1/*', 'srv2/read'],
            tools_blacklist: ['srv2/write'],
            log_requests: true,
            rate_limit: { requests_per_minute: 120 },
            auth: { enabled: true, token: 'secret-token' },
            allowed_projects: ['proj-1'],
            allow_all_servers: false
        });
    });

    it('removes a profile', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProfiles({
                'to-remove': {
                    tools_whitelist: ['*'],
                    tools_blacklist: [],
                    log_requests: false,
                    rate_limit: null,
                    auth: null,
                    allowed_projects: [],
                    allow_all_servers: true
                }
            })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProfilesPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading profiles...')).not.toBeInTheDocument();
        });

        const removeButton = await screen.findByTitle('Remove Profile');
        await fireEvent.click(removeButton);

        expect(global.confirm).toHaveBeenCalled();
        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.profiles).toEqual({});
    });

    it('edits an existing profile', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProfiles({
                'edit-me': {
                    tools_whitelist: ['*'],
                    tools_blacklist: [],
                    log_requests: false,
                    rate_limit: { requests_per_minute: 30 },
                    auth: { enabled: true, token: 'old-token' },
                    allowed_projects: [],
                    allow_all_servers: true
                }
            })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProfilesPage);

        const editButton = await screen.findByTitle('Edit Profile');
        await fireEvent.click(editButton);

        const editHeading = await screen.findByText('Edit Profile');
        const editSection = editHeading.closest('section');
        const scoped = within(editSection);

        await fireEvent.input(scoped.getByLabelText('Whitelist'), { target: { value: 'srv/*' } });
        await fireEvent.input(scoped.getByLabelText('Blacklist'), { target: { value: 'srv/delete' } });
        await fireEvent.input(scoped.getByLabelText('Rate limit (req/min)'), { target: { value: '50' } });
        await fireEvent.click(scoped.getByLabelText('Log requests'));
        await fireEvent.input(scoped.getByLabelText('Profile token'), { target: { value: 'new-token' } });

        await fireEvent.click(scoped.getByText('Save Changes'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.profiles['edit-me']).toEqual({
            tools_whitelist: ['srv/*'],
            tools_blacklist: ['srv/delete'],
            log_requests: true,
            rate_limit: { requests_per_minute: 50 },
            auth: { enabled: true, token: 'new-token' },
            allowed_projects: [],
            allow_all_servers: true
        });
    });
});
