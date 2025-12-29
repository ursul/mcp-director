import { render, screen, waitFor, fireEvent, within } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import ProjectsPage from './+page.svelte';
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

const configWithProjects = ({ projects, servers }) => ({
    ...baseConfig,
    projects,
    servers
});

describe('Projects Page', () => {
    beforeEach(() => {
        vi.clearAllMocks();
        global.confirm = vi.fn(() => true);
    });

    it('loads and displays projects', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProjects({
                projects: {
                    'proj-1': { servers: ['srv-1'], overrides: {} },
                    'proj-2': { servers: [], overrides: {} }
                },
                servers: {
                    'srv-1': { transport: 'http', url: 'http://api.example.com', env: {} }
                }
            })
        });
        render(ProjectsPage);

        await waitFor(() => {
            expect(screen.getByText('proj-1')).toBeInTheDocument();
            expect(screen.getByText('proj-2')).toBeInTheDocument();
        });
    });

    it('creates a new project with overrides', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProjects({
                projects: {},
                servers: {
                    'srv-1': { transport: 'http', url: 'http://api.example.com', env: {} },
                    'srv-2': { transport: 'http', url: 'http://api.example.com', env: {} }
                }
            })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProjectsPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading projects...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Next Venture');
        const srv1Checkbox = await screen.findByLabelText('srv-1');
        const createButton = screen.getByText('Create Project');

        await fireEvent.input(nameInput, { target: { value: 'new-proj' } });
        await fireEvent.click(srv1Checkbox);

        const argsInput = await screen.findByLabelText('Args override for srv-1');
        const envInput = await screen.findByLabelText('Env override for srv-1');
        await fireEvent.input(argsInput, { target: { value: '--flag value' } });
        await fireEvent.input(envInput, { target: { value: 'FOO=bar' } });

        await fireEvent.click(createButton);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.projects['new-proj']).toEqual({
            servers: ['srv-1'],
            overrides: {
                'srv-1': {
                    args: ['--flag', 'value'],
                    env: { FOO: 'bar' }
                }
            }
        });
    });

    it('removes a project', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProjects({
                projects: {
                    'proj-1': { servers: [], overrides: {} }
                },
                servers: {}
            })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProjectsPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading projects...')).not.toBeInTheDocument();
        });

        const removeButton = await screen.findByTitle('Remove Project');
        await fireEvent.click(removeButton);

        expect(global.confirm).toHaveBeenCalled();
        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.projects).toEqual({});
    });

    it('edits an existing project with overrides', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithProjects({
                projects: {
                    'proj-edit': {
                        servers: ['srv-1'],
                        overrides: { 'srv-1': { env: { FOO: 'bar' } } }
                    }
                },
                servers: {
                    'srv-1': { transport: 'http', url: 'http://api.example.com', env: {} },
                    'srv-2': { transport: 'http', url: 'http://api.example.com', env: {} }
                }
            })
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ProjectsPage);

        const editButton = await screen.findByTitle('Edit Project');
        await fireEvent.click(editButton);

        const editHeading = await screen.findByText('Edit Project');
        const editSection = editHeading.closest('section');
        const scoped = within(editSection);

        const srv2Checkbox = await scoped.findByLabelText('srv-2');
        await fireEvent.click(srv2Checkbox);

        const argsInput = await scoped.findByLabelText('Args override for srv-2');
        await fireEvent.input(argsInput, { target: { value: '--debug' } });

        await fireEvent.click(scoped.getByText('Save Changes'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.projects['proj-edit']).toEqual({
            servers: ['srv-1', 'srv-2'],
            overrides: {
                'srv-1': { env: { FOO: 'bar' } },
                'srv-2': { args: ['--debug'] }
            }
        });
    });
});
