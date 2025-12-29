import { render, screen, waitFor, fireEvent, within } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import ServersPage from './+page.svelte';
import * as api from '$lib/api';
import { addToast } from '$lib/toast';

vi.mock('$lib/api', () => ({
    getBackends: vi.fn(),
    getBackendStatus: vi.fn(),
    getCatalog: vi.fn(),
    getConfig: vi.fn(),
    updateConfig: vi.fn()
}));

vi.mock('$lib/toast', () => ({
    addToast: vi.fn()
}));

const baseConfig = {
    version: '1.0',
    settings: {
        log_level: 'info',
        namespace_strategy: 'prefix',
        default_project: null,
        http: { enabled: true, host: '127.0.0.1', port: 3000 },
        stdio: { enabled: false },
        web: { enabled: true },
        auth: { enabled: false, username: 'admin' },
        disabled_tools: []
    },
    servers: {},
    projects: {},
    profiles: {}
};

const configWithServers = (servers) => ({
    ...baseConfig,
    servers
});

describe('Servers Page', () => {
    beforeEach(() => {
        vi.clearAllMocks();
        global.confirm = vi.fn(() => true);
    });

    it('loads and displays servers', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'server-1': { transport: 'http', url: 'http://api.example.com', env: {} }
            })
        });
        api.getBackends.mockResolvedValue({
            servers: ['server-1']
        });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.getByText('server-1')).toBeInTheDocument();
            expect(screen.getByText('healthy')).toBeInTheDocument();
        });
    });

    it('adds a new subprocess server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({})
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const commandInput = screen.getByPlaceholderText('python, node, etc.');
        const argsInput = screen.getByPlaceholderText('-u myserver.py');
        const addButton = screen.getByText('Add Server');

        await fireEvent.input(nameInput, { target: { value: 'new-server' } });
        await fireEvent.input(commandInput, { target: { value: 'node' } });
        await fireEvent.input(argsInput, { target: { value: 'script.js' } });

        await fireEvent.click(addButton);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers['new-server']).toEqual({
            transport: 'subprocess',
            command: 'node',
            args: ['script.js'],
            env: {}
        });
    });

    it('adds a new HTTP server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({})
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const transportSelect = screen.getByLabelText('Transport');
        await fireEvent.change(transportSelect, { target: { value: 'http' } });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const urlInput = screen.getByPlaceholderText('http://localhost:8080/mcp');
        const addButton = screen.getByText('Add Server');

        await fireEvent.input(nameInput, { target: { value: 'http-server' } });
        await fireEvent.input(urlInput, { target: { value: 'http://api.example.com' } });

        await fireEvent.click(addButton);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers['http-server']).toEqual({
            transport: 'http',
            url: 'http://api.example.com',
            env: {}
        });
    });

    it('removes a server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'to-remove': { transport: 'http', url: 'http://api.example.com', env: {} }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['to-remove'] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const removeButton = await screen.findByTitle('Remove Server');
        await fireEvent.click(removeButton);

        expect(global.confirm).toHaveBeenCalled();
        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers).toEqual({});
    });

    it('edits an existing server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'edit-me': {
                    transport: 'subprocess',
                    command: 'node',
                    args: ['old.js'],
                    env: { FOO: 'bar' }
                }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['edit-me'] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        const editButton = await screen.findByTitle('Edit Server');
        await fireEvent.click(editButton);

        const editHeading = await screen.findByText('Edit Server');
        const editSection = editHeading.closest('section');
        const scoped = within(editSection);

        await fireEvent.input(scoped.getByLabelText('Command'), { target: { value: 'python' } });
        await fireEvent.input(scoped.getByLabelText('Arguments'), { target: { value: 'script.py' } });

        await fireEvent.click(scoped.getByText('Save Changes'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers['edit-me']).toEqual({
            transport: 'subprocess',
            command: 'python',
            args: ['script.py'],
            env: { FOO: 'bar' }
        });
    });

    it('shows an error when configuration fails to load', async () => {
        api.getConfig.mockResolvedValue({ status: 'error', message: 'Broken config' });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.getByText('Broken config')).toBeInTheDocument();
        });
    });

    it('renders unhealthy, unknown, and stopped server statuses', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'bad-server': { transport: 'http', url: 'http://bad.example.com', env: {} },
                'unknown-server': { transport: 'subprocess', command: 'node', args: [], env: {} },
                'stopped-server': { transport: 'http', url: 'http://stop.example.com', env: {} }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['bad-server', 'unknown-server'] });
        api.getBackendStatus.mockImplementation((name) => {
            if (name === 'bad-server') {
                return Promise.resolve({ status: 'unhealthy' });
            }
            return Promise.reject(new Error('boom'));
        });
        api.getCatalog.mockResolvedValue({ status: 'error', message: 'no catalog' });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.getByText('unhealthy')).toBeInTheDocument();
            expect(screen.getByText('unknown')).toBeInTheDocument();
            expect(screen.getByText('stopped')).toBeInTheDocument();
        });
    });

    it('alerts when adding a duplicate server name', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                duplicate: { transport: 'subprocess', command: 'node', args: [], env: {} }
            })
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const commandInput = screen.getByPlaceholderText('python, node, etc.');
        await fireEvent.input(nameInput, { target: { value: 'duplicate' } });
        await fireEvent.input(commandInput, { target: { value: 'node' } });

        await fireEvent.click(screen.getByText('Add Server'));
        expect(addToast).toHaveBeenCalledWith('Server "duplicate" already exists.', 'warning');
        expect(api.updateConfig).not.toHaveBeenCalled();
    });

    it('alerts when adding a server fails to save', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({})
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });
        api.updateConfig.mockResolvedValue({ status: 'error', message: 'nope' });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const commandInput = screen.getByPlaceholderText('python, node, etc.');
        await fireEvent.input(nameInput, { target: { value: 'new-server' } });
        await fireEvent.input(commandInput, { target: { value: 'node' } });

        await fireEvent.click(screen.getByText('Add Server'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });
        expect(addToast).toHaveBeenCalledWith('Error adding server: nope', 'error');
    });

    it('alerts when configuration is not loaded', async () => {
        api.getConfig.mockResolvedValue({ status: 'unauthorized' });
        api.getBackends.mockResolvedValue({ status: 'unauthorized' });
        api.getCatalog.mockResolvedValue({ status: 'unauthorized' });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const commandInput = screen.getByPlaceholderText('python, node, etc.');
        await fireEvent.input(nameInput, { target: { value: 'new-server' } });
        await fireEvent.input(commandInput, { target: { value: 'node' } });

        await fireEvent.click(screen.getByText('Add Server'));
        expect(addToast).toHaveBeenCalledWith('Configuration is not loaded yet.', 'warning');
    });

    it('manages environment rows in the add form', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({})
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        expect(screen.getAllByPlaceholderText('ENV_KEY')).toHaveLength(1);
        await fireEvent.click(screen.getByText('Add param'));
        expect(screen.getAllByPlaceholderText('ENV_KEY')).toHaveLength(2);

        let removeButtons = screen.getAllByTitle('Remove param');
        await fireEvent.click(removeButtons[0]);
        expect(screen.getAllByPlaceholderText('ENV_KEY')).toHaveLength(1);

        removeButtons = screen.getAllByTitle('Remove param');
        await fireEvent.click(removeButtons[0]);
        expect(screen.getAllByPlaceholderText('ENV_KEY')).toHaveLength(1);
    });

    it('edits an HTTP server and cancels the edit', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'http-edit': { transport: 'http', url: 'http://api.example.com', env: {} }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['http-edit'] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        const editButton = await screen.findByTitle('Edit Server');
        await fireEvent.click(editButton);

        expect(screen.getByLabelText('Server URL')).toBeInTheDocument();
        await fireEvent.click(screen.getByText('Cancel'));
        expect(screen.queryByText('Edit Server')).not.toBeInTheDocument();
    });

    it('applies catalog parameters when adding a server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({})
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({
            status: 'ok',
            catalog: {
                servers: [
                    {
                        id: 'catalog-server',
                        connections: [
                            {
                                transport: 'subprocess',
                                params: [
                                    {
                                        id: 'api_key',
                                        label: 'API key',
                                        required: true,
                                        target: { pointer: '/env/API_KEY', format: 'bearer' }
                                    },
                                    {
                                        id: 'arg0',
                                        label: 'Arg 0',
                                        example: 'serve',
                                        target: { pointer: '/args/0' }
                                    }
                                ]
                            }
                        ]
                    }
                ]
            }
        });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const nameInput = screen.getByPlaceholderText('e.g. My Backend');
        const commandInput = screen.getByPlaceholderText('python, node, etc.');
        await fireEvent.input(nameInput, { target: { value: 'catalog-server' } });
        await fireEvent.input(commandInput, { target: { value: 'node' } });

        await waitFor(() => {
            expect(screen.getByText('Catalog parameters')).toBeInTheDocument();
        });

        await fireEvent.click(screen.getByText('Add Server'));
        expect(addToast).toHaveBeenCalledWith(expect.stringContaining('API key'), 'warning');
        expect(api.updateConfig).not.toHaveBeenCalled();

        await fireEvent.input(screen.getByLabelText(/API key/i), { target: { value: 'token' } });
        await fireEvent.click(screen.getByText('Add Server'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers['catalog-server']).toEqual({
            transport: 'subprocess',
            command: 'node',
            args: ['serve'],
            env: { API_KEY: 'Bearer token' }
        });
    });

    it('prefills catalog parameters when editing a server', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'catalog-edit': {
                    transport: 'http',
                    url: 'http://api.example.com',
                    env: { API_KEY: 'Bearer token', MODE: 'fast' }
                }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['catalog-edit'] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.updateConfig.mockResolvedValue({ status: 'ok' });
        api.getCatalog.mockResolvedValue({
            status: 'ok',
            catalog: {
                servers: [
                    {
                        id: 'catalog-edit',
                        connections: [
                            {
                                transport: 'http',
                                url: 'http://api.example.com',
                                params: [
                                    {
                                        id: 'api_key',
                                        label: 'API key',
                                        required: true,
                                        sensitive: true,
                                        target: { pointer: '/env/API_KEY', format: 'bearer' }
                                    },
                                    {
                                        id: 'mode',
                                        label: 'Mode',
                                        enum: ['fast', 'slow'],
                                        target: { pointer: '/env/MODE' }
                                    }
                                ]
                            }
                        ]
                    }
                ]
            }
        });

        render(ServersPage);

        const editButton = await screen.findByTitle('Edit Server');
        await fireEvent.click(editButton);

        const editHeading = await screen.findByText('Edit Server');
        const editSection = editHeading.closest('section');
        const scoped = within(editSection);
        const apiInput = scoped.getByLabelText(/API key/i);
        const modeSelect = scoped.getByLabelText(/Mode/i);

        expect(apiInput.value).toBe('Bearer token');
        expect(modeSelect.value).toBe('fast');

        await fireEvent.input(apiInput, { target: { value: 'newtoken' } });
        await fireEvent.change(modeSelect, { target: { value: 'slow' } });
        await fireEvent.click(scoped.getByText('Save Changes'));

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.servers['catalog-edit'].env).toEqual({
            API_KEY: 'Bearer newtoken',
            MODE: 'slow'
        });
    });

    it('does not remove a server when confirmation is cancelled', async () => {
        global.confirm = vi.fn(() => false);
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: configWithServers({
                'to-keep': { transport: 'http', url: 'http://api.example.com', env: {} }
            })
        });
        api.getBackends.mockResolvedValue({ servers: ['to-keep'] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });
        api.getCatalog.mockResolvedValue({ status: 'ok', catalog: { servers: [] } });

        render(ServersPage);

        await waitFor(() => {
            expect(screen.queryByText('Loading servers...')).not.toBeInTheDocument();
        });

        const removeButton = await screen.findByTitle('Remove Server');
        await fireEvent.click(removeButton);

        expect(global.confirm).toHaveBeenCalled();
        expect(api.updateConfig).not.toHaveBeenCalled();
    });
});
