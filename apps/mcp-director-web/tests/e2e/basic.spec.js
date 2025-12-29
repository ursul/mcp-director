import { test, expect } from '@playwright/test';

test.describe.serial('MCP Director UI', () => {
	test('dashboard shows empty state', async ({ page }) => {
		await page.goto('/');

		await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible();
		await expect(page.getByText('No active servers found.')).toBeVisible();
		await expect(page.getByText('No tools registered yet.')).toBeVisible();
	});

	test('project and profile flow updates endpoints', async ({ page }) => {
		await page.goto('/projects');
		await expect(page.getByRole('heading', { name: 'Projects' })).toBeVisible();

		await page.fill('#add-project-name', 'alpha');
		await page.getByRole('button', { name: 'Create Project' }).click();
		await expect(page.getByRole('cell', { name: 'alpha' })).toBeVisible();

		await page.goto('/profiles');
		await expect(page.getByRole('heading', { name: 'Client Profiles' })).toBeVisible();

		await page.fill('#add-profile-name', 'qa');
		await page.getByRole('button', { name: 'Create Profile' }).click();
		await expect(page.getByRole('cell', { name: 'qa' })).toBeVisible();

		await page.goto('/endpoints');
		await expect(page.getByRole('heading', { name: 'Endpoints' })).toBeVisible();

		await page.getByLabel('Project').selectOption('alpha');
		await page.getByLabel('Profile').selectOption('qa');

		await expect(page.getByRole('cell', { name: /project=alpha/ }).first()).toBeVisible();
		await expect(page.getByRole('cell', { name: /profile=qa/ }).first()).toBeVisible();
		await expect(page.getByText('"director-sse"')).toBeVisible();
	});
});
