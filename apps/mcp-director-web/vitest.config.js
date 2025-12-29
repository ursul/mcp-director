import { defineConfig } from 'vitest/config';
import { sveltekit } from '@sveltejs/kit/vite';
import { svelteTesting } from '@testing-library/svelte/vite';

export default defineConfig({
	plugins: [sveltekit(), svelteTesting()],
	test: {
		globals: true,
		include: ['src/**/*.{test,spec}.{js,ts}'],
		environment: 'jsdom',
		setupFiles: ['./vitest-setup.js'],
		alias: {
			'$app': '/projects/development/software/mcp-director/apps/mcp-director-web/.svelte-kit/runtime/app',
			'$lib': '/projects/development/software/mcp-director/apps/mcp-director-web/src/lib'
		},
		coverage: {
			provider: 'v8',
			reporter: ['text', 'json-summary', 'html'],
			reportsDirectory: './coverage',
			thresholds: {
				lines: 70,
				functions: 65,
				branches: 60,
				statements: 70
			}
		}
	}
});
