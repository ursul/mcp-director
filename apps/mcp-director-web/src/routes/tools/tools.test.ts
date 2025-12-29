import { render, screen, waitFor, within, fireEvent } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import ToolsPage from './+page.svelte';
import * as api from '$lib/api';

vi.mock('$lib/api', () => ({
    getConfig: vi.fn(),
    getTools: vi.fn(),
    updateConfig: vi.fn()
}));

describe('Tools Page', () => {
    beforeEach(() => {
        vi.clearAllMocks();
    });

    it('loads and displays tools with server information', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: { version: '1.0', settings: { disabled_tools: [] } }
        });
        api.getTools.mockResolvedValue({
            tools: [
                { name: 'tool-1', description: 'desc-1', server_name: 'srv-A' },
                { name: 'tool-2', description: 'desc-2', server_name: 'srv-B' }
            ]
        });

        render(ToolsPage);

        await waitFor(() => {
            const table = screen.getByRole('table');
            expect(within(table).getByText('tool-1')).toBeInTheDocument();
            expect(within(table).getByText('srv-A')).toBeInTheDocument();
            expect(within(table).getByText('tool-2')).toBeInTheDocument();
            expect(within(table).getByText('srv-B')).toBeInTheDocument();
        });
    });

    it('shows empty state when no tools are available', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: { version: '1.0', settings: { disabled_tools: [] } }
        });
        api.getTools.mockResolvedValue({ tools: [] });

        render(ToolsPage);

        await waitFor(() => {
            expect(screen.getByText('No tools found')).toBeInTheDocument();
        });
    });

    it('filters tools by query, status, and resets invalid server filter', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: { version: '1.0', settings: { disabled_tools: [] } }
        });
        api.getTools.mockResolvedValue({
            tools: [
                { name: 'alpha', description: 'fast', server_name: 'srv-A', disabled: false },
                { name: 'beta', description: 'slow', server_name: 'srv-B', disabled: true }
            ]
        });

        render(ToolsPage);

        await waitFor(() => {
            expect(screen.getByText('alpha')).toBeInTheDocument();
        });

        const searchInput = screen.getByPlaceholderText('Search tools');
        await fireEvent.input(searchInput, { target: { value: 'nope' } });
        expect(screen.getByText('No matching tools')).toBeInTheDocument();

        await fireEvent.input(searchInput, { target: { value: '' } });
        const serverSelect = screen.getByLabelText('Server');
        await fireEvent.change(serverSelect, { target: { value: 'srv-A' } });
        expect(screen.getByText('alpha')).toBeInTheDocument();
        expect(screen.queryByText('beta')).not.toBeInTheDocument();

        const statusSelect = screen.getByLabelText('Status');
        await fireEvent.change(statusSelect, { target: { value: 'disabled' } });
        expect(screen.getByText('No matching tools')).toBeInTheDocument();
    });

    it('toggles tool disabled state and updates config', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: { version: '1.0', settings: { disabled_tools: ['beta'] } }
        });
        api.getTools.mockResolvedValue({
            tools: [
                { name: 'beta', description: 'slow', server_name: 'srv-B', disabled: true },
                { name: 'alpha', description: 'fast', server_name: 'srv-A', disabled: false }
            ]
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ToolsPage);

        const enableButton = await screen.findByText('Enable');
        await fireEvent.click(enableButton);

        await waitFor(() => {
            expect(api.updateConfig).toHaveBeenCalled();
        });

        const updatedConfig = api.updateConfig.mock.calls[0][0];
        expect(updatedConfig.settings.disabled_tools).toEqual([]);
        const betaRow = screen.getByText('beta').closest('tr');
        expect(within(betaRow).getByText('Disable')).toBeInTheDocument();
    });

    it('surfaces update errors when toggling tools', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: { version: '1.0', settings: { disabled_tools: [] } }
        });
        api.getTools.mockResolvedValue({
            tools: [
                { name: 'alpha', description: 'fast', server_name: 'srv-A', disabled: false }
            ]
        });
        api.updateConfig.mockResolvedValue({ status: 'error', message: 'nope' });

        render(ToolsPage);

        const disableButton = await screen.findByText('Disable');
        await fireEvent.click(disableButton);

        await waitFor(() => {
            expect(screen.getByText('nope')).toBeInTheDocument();
        });
    });
});
