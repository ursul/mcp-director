import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [sveltekit()],
	server: {
		proxy: {
			'/api': process.env.MCP_DIRECTOR_API_URL || 'http://localhost:3000'
		}
	}
});
