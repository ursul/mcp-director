import { render, screen, waitFor, fireEvent } from '@testing-library/svelte';
import { describe, it, expect, vi } from 'vitest';
import ConfigPage from './+page.svelte';
import * as api from '$lib/api';

vi.mock('$lib/api', () => ({
    getConfig: vi.fn(),
    updateConfig: vi.fn(),
    reloadConfig: vi.fn()
}));

describe('Config Page', () => {
    const mockConfig = { key: 'value' };

    it('loads and displays config', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: mockConfig
        });

        render(ConfigPage);

        await waitFor(() => {
            expect(screen.getByPlaceholderText('Paste your JSON configuration here...')).toHaveValue(JSON.stringify(mockConfig, null, 2));
        });
    });

    it('shows error if config loading fails', async () => {
        api.getConfig.mockResolvedValue({
            status: 'error',
            message: 'Failed to load'
        });

        render(ConfigPage);

        await waitFor(() => {
            expect(screen.getByText('Failed to load')).toBeInTheDocument();
        });
    });

    it('saves updated config', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: mockConfig
        });
        api.updateConfig.mockResolvedValue({ status: 'ok' });

        render(ConfigPage);

        const textarea = await screen.findByPlaceholderText('Paste your JSON configuration here...');
        const newConfig = { key: 'new-value' };
        
        await fireEvent.input(textarea, { target: { value: JSON.stringify(newConfig) } });
        
        const saveButton = screen.getByText('Save & Apply');
        await fireEvent.click(saveButton);

        expect(api.updateConfig).toHaveBeenCalledWith(newConfig);
        await waitFor(() => {
            expect(screen.getByText('Config saved and reloaded successfully!')).toBeInTheDocument();
        });
    });

    it('shows error on invalid JSON', async () => {
        api.getConfig.mockResolvedValue({
            status: 'ok',
            config: mockConfig
        });

        render(ConfigPage);

        const textarea = await screen.findByPlaceholderText('Paste your JSON configuration here...');
        await fireEvent.input(textarea, { target: { value: 'invalid json' } });
        
        const saveButton = screen.getByText('Save & Apply');
        await fireEvent.click(saveButton);

        expect(screen.getByText(/Invalid JSON/)).toBeInTheDocument();
    });
});
