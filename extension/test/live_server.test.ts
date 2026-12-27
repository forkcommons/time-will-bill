import { spawn, type ChildProcess } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { ApiClient } from '../src/lib/api';

function findTwbBinary(): string | null {
  const candidates = [
    path.resolve(__dirname, '..', '..', 'target', 'debug', process.platform === 'win32' ? 'twb.exe' : 'twb'),
    path.resolve(__dirname, '..', '..', 'target', 'release', process.platform === 'win32' ? 'twb.exe' : 'twb'),
  ];
  return candidates.find((p) => existsSync(p)) ?? null;
}

async function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = createServer();
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close();
        reject(new Error('Could not bind ephemeral port'));
        return;
      }
      const port = addr.port;
      srv.close(() => resolve(port));
    });
    srv.on('error', reject);
  });
}

async function waitForHealth(baseUrl: string): Promise<void> {
  for (let i = 0; i < 60; i += 1) {
    try {
      const res = await fetch(`${baseUrl}/api/v1/health`);
      if (res.ok) return;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`twb server at ${baseUrl} did not become healthy`);
}

describe('extension live twb-server integration', () => {
  it('signs in, creates client/project/task, and drives full timer lifecycle', async () => {
    const bin = findTwbBinary();
    expect(bin, 'twb binary must exist for live integration test').toBeTruthy();

    const dataDir = mkdtempSync(path.join(os.tmpdir(), 'twb-ext-live-'));
    const port = await freePort();
    const baseUrl = `http://127.0.0.1:${port}`;
    const child: ChildProcess = spawn(
      bin!,
      ['--data', dataDir, '--listen', '127.0.0.1', '--port', String(port), '--no-browser'],
      { stdio: 'ignore' },
    );

    try {
      await waitForHealth(baseUrl);
      const code = readFileSync(path.join(dataDir, 'setup.code'), 'utf8').trim();
      const setupRes = await fetch(`${baseUrl}/api/v1/setup`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', 'x-twb': '1' },
        body: JSON.stringify({
          office_name: 'Extension Test Office',
          username: 'admin',
          password: 'TestPassword123!',
          currency: 'USD',
          timezone: 'UTC',
          code,
        }),
      });
      expect(setupRes.status).toBe(201);

      const info = await ApiClient.testPublicServerInfo(baseUrl);
      expect(info.ok).toBe(true);

      const login = await ApiClient.loginWithPassword(baseUrl, 'admin', 'TestPassword123!');
      expect(login.ok).toBe(true);
      expect(login.token?.startsWith('tt_')).toBe(true);

      const client = new ApiClient(baseUrl, login.token!);
      const session = await client.validateSession();
      expect(session.ok).toBe(true);

      const createdClient = await client.createClient({ name: 'Ext Client' });
      const clientId = createdClient.client?.id;
      expect(clientId).toBeTruthy();

      const createdProject = await client.createProject({ name: 'Ext Project', clientId });
      const projectId = createdProject.project?.id;
      expect(projectId).toBeTruthy();

      const createdTask = await client.createTask({ name: 'Ext Task', projectId: projectId! });
      const taskId = createdTask.task?.id;
      expect(taskId).toBeTruthy();

      await client.startTimer({ projectId, taskId, notes: 'Testing extension live' });
      const running = await client.getTimerStatus();
      expect(running.active).toBe(true);
      expect(running.timer?.project_id).toBe(projectId);

      await client.sendHeartbeat();
      await client.pauseTimer();
      const paused = await client.getTimerStatus();
      expect(paused.timer?.paused).toBe(true);

      await client.resumeTimer();
      const resumed = await client.getTimerStatus();
      expect(resumed.timer?.paused).toBe(false);

      await client.stopTimer();
      const stopped = await client.getTimerStatus();
      expect(stopped.active).toBe(false);
    } finally {
      child.kill();
      await new Promise((r) => setTimeout(r, 300));
      rmSync(dataDir, { recursive: true, force: true });
    }
  });
});
