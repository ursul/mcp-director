import { render, screen, waitFor, within, fireEvent } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import Page from './+page.svelte';
import * as api from '$lib/api';

vi.mock('$lib/api', () => ({
    getBackends: vi.fn(),
    getBackendStatus: vi.fn(),
    getClients: vi.fn(),
    getConfig: vi.fn(),
    getTools: vi.fn(),
    enableAuth: vi.fn(),
    login: vi.fn(),
    reloadConfig: vi.fn(),
    updateConfig: vi.fn()
}));

const baseConfig = {
    version: '1.0',
    settings: {
        http: { enabled: true, host: '127.0.0.1', port: 3000 },
        stdio: { enabled: false },
        web: { enabled: true },
        auth: { enabled: false, username: 'admin' },
        namespace_strategy: 'prefix',
        disabled_tools: []
    },
    servers: {},
    projects: {},
    profiles: {}
};

describe('Dashboard Page', () => {
    beforeEach(() => {
        vi.clearAllMocks();
    });

    it('shows loading state initially', () => {
        api.getConfig.mockReturnValue(new Promise(() => {}));
        api.getBackends.mockReturnValue(new Promise(() => {}));
        api.getTools.mockReturnValue(new Promise(() => {}));
        api.getClients.mockReturnValue(new Promise(() => {}));
        
        render(Page);
        
        expect(screen.getByText('Loading your data...')).toBeInTheDocument();
    });

    it('renders backends and tools after loading', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: {
                ...baseConfig,
                servers: {
                    'server-1': { transport: 'http', url: 'http://api.example.com', env: {} },
                    'server-2': { transport: 'http', url: 'http://api2.example.com', env: {} }
                }
            }
        });
        api.getBackends.mockResolvedValue({
            servers: ['server-1', 'server-2']
        });
        api.getTools.mockResolvedValue({
            tools: [
                { name: 'tool-1', description: 'desc-1' },
                { name: 'tool-2', description: 'desc-2' }
            ]
        });
        api.getClients.mockResolvedValue({ status: 'ok', clients: [] });
        api.getBackendStatus.mockResolvedValue({ status: 'healthy' });

        render(Page);

        await waitFor(() => {
            expect(screen.queryByText('Loading your data...')).not.toBeInTheDocument();
        });

        expect(screen.getByText('server-1')).toBeInTheDocument();
        expect(screen.getByText('server-2')).toBeInTheDocument();

        const toolsCard = screen.getByText('Registered tools').closest('div')?.parentElement;
        expect(toolsCard).not.toBeNull();
        expect(within(toolsCard).getByText('2')).toBeInTheDocument();
    });

    it('shows error message on failure', async () => {
        api.getBackends.mockRejectedValue(new Error('Failed to fetch'));
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: baseConfig
        });
        api.getTools.mockResolvedValue({ tools: [] });
        api.getClients.mockResolvedValue({ status: 'ok', clients: [] });

        render(Page);

        await waitFor(() => {
            expect(screen.getByText('Failed to fetch')).toBeInTheDocument();
        });
    });

    it('enables authentication and saves credentials', async () => {
        api.getConfig.mockResolvedValue({ status: 'ok', config: baseConfig });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getTools.mockResolvedValue({ tools: [] });
        api.getClients.mockResolvedValue({ status: 'ok', clients: [] });
        api.enableAuth.mockResolvedValue({
            status: 'ok',
            config: {
                ...baseConfig,
                settings: {
                    ...baseConfig.settings,
                    auth: { enabled: true, username: 'admin', password_hash: 'hashed' }
                }
            }
        });

        render(Page);

        const toggle = await screen.findByLabelText('Toggle authentication');
        await fireEvent.click(toggle);

        await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'secret' } });
        await fireEvent.input(screen.getByLabelText('Confirm password'), { target: { value: 'secret' } });
        await fireEvent.click(screen.getByText('Enable auth'));

        await waitFor(() => {
            expect(api.enableAuth).toHaveBeenCalled();
        });

        expect(api.enableAuth).toHaveBeenCalledWith('admin', 'secret');
        expect(api.login).toHaveBeenCalledWith('admin', 'secret');
        expect(screen.getByText('Authentication enabled.')).toBeInTheDocument();
    });

    it('shows validation error when password is missing', async () => {
        api.getConfig.mockResolvedValue({ status: 'ok', config: baseConfig });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getTools.mockResolvedValue({ tools: [] });
        api.getClients.mockResolvedValue({ status: 'ok', clients: [] });

        render(Page);

        const toggle = await screen.findByLabelText('Toggle authentication');
        await fireEvent.click(toggle);
        await fireEvent.click(screen.getByText('Enable auth'));

        expect(screen.getByText('Password is required.')).toBeInTheDocument();
        expect(api.updateConfig).not.toHaveBeenCalled();
    });

    it('disables authentication with a toggle', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: {
                ...baseConfig,
                settings: {
                    ...baseConfig.settings,
                    auth: { enabled: true, username: 'admin' }
                }
            }
        });
        api.getBackends.mockResolvedValue({ servers: [] });
        api.getTools.mockResolvedValue({ tools: [] });
        api.getClients.mockResolvedValue({ status: 'ok', clients: [] });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(Page);

        const toggle = await screen.findByLabelText('Toggle authentication');
        await fireEvent.click(toggle);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.settings.auth.enabled).toBe(false);
        expect(screen.getByText('Authentication disabled.')).toBeInTheDocument();
    });

    it('renders stopped and unknown server statuses with formatted endpoints', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: {
                ...baseConfig,
                servers: {
                    'run-unhealthy': { transport: 'http', url: 'http://api.example.com', env: {} },
                    'run-unknown': { transport: 'subprocess', command: 'node', args: [], env: {} },
                    'stopped-one': { transport: 'http', url: 'http://api2.example.com', env: {} }
                }
            }
        });
        api.getBackends.mockResolvedValue({ servers: ['run-unhealthy', 'run-unknown'] });
        api.getBackendStatus.mockImplementation((name) => {
            if (name === 'run-unhealthy') {
                return Promise.resolve({ status: 'unhealthy' });
            }
            if (name === 'run-unknown') {
                return Promise.reject(new Error('boom'));
            }
            return Promise.resolve({ status: 'healthy' });
        });
        api.getTools.mockResolvedValue({ tools: [] });
        api.getClients.mockResolvedValue({
            status: 'ok',
            clients: [
                {
                    endpoint: 'http://example.com/mcp',
                    params: { region: 'us', tier: 'gold' },
                    last_request_ms: 1710000000000
                }
            ]
        });

        render(Page);

        await waitFor(() => {
            expect(screen.getAllByText('Unhealthy').length).toBeGreaterThan(0);
            expect(screen.getAllByText('Unknown').length).toBeGreaterThan(0);
            expect(screen.getAllByText('Stopped').length).toBeGreaterThan(0);
        });

        expect(screen.getByText('Anonymous')).toBeInTheDocument();
        expect(screen.getByText('http://example.com/mcp?region=us&tier=gold')).toBeInTheDocument();
    });
});
