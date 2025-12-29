import { describe, it, expect, vi, afterEach } from 'vitest';

async function importAuth() {
    return await import('./auth');
}

describe('auth', () => {
    afterEach(() => {
        vi.unstubAllGlobals();
        vi.resetModules();
    });

    it('returns csrf token from cookies', async () => {
        vi.stubGlobal('document', { cookie: 'a=1; mcp_director_csrf=token123; b=2' });
        const auth = await importAuth();

        expect(auth.getCsrfToken()).toBe('token123');
    });

    it('returns empty string when csrf cookie is missing', async () => {
        vi.stubGlobal('document', { cookie: 'a=1; b=2' });
        const auth = await importAuth();

        expect(auth.getCsrfToken()).toBe('');
    });

    it('handles missing document gracefully', async () => {
        vi.stubGlobal('document', undefined);
        const auth = await importAuth();

        expect(auth.getCsrfToken()).toBe('');
    });
});
