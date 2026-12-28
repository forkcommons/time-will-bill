/**
 * Popup UI controller: live running timer view + cascading client -> project -> task
 * pickers with inline create and optional active-tab URL suggestion.
 */

import {
  ApiClient,
  TwbApiError,
  elapsedSecondsFromTimer,
  formatElapsedHhMm,
  type ClientItem,
  type ProjectItem,
  type TaskItem,
  type TimerRecord,
} from './lib/api';
import { tryGetExtensionApi, type ExtensionApi } from './lib/browser';
import { enhanceSelect, type PickerHandle } from './lib/picker';
import { suggestProjectFromUrl } from './lib/url_suggest';

const CLOSED_TASK_STATUSES = new Set(['done', 'cancelled']);

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`Missing element #${id}`);
  return el as T;
}

export function initPopup(api: ExtensionApi, fetchImpl?: typeof fetch): void {
  const els = {
    message: byId<HTMLDivElement>('message'),
    extVersion: document.getElementById('ext-version'),
    idleBanner: byId<HTMLDivElement>('idle-banner'),
    idleYesBtn: byId<HTMLButtonElement>('idle-yes-btn'),
    idleStopBtn: byId<HTMLButtonElement>('idle-stop-btn'),
    needSetup: byId<HTMLDivElement>('need-setup'),
    goSettings: byId<HTMLButtonElement>('go-settings'),
    openOptions: byId<HTMLAnchorElement>('open-options'),
    runningView: byId<HTMLDivElement>('running-view'),
    idleView: byId<HTMLDivElement>('idle-view'),
    elapsed: byId<HTMLDivElement>('elapsed'),
    pausedBadge: byId<HTMLDivElement>('paused-badge'),
    runningProject: byId<HTMLElement>('running-project'),
    runningTaskWrap: byId<HTMLSpanElement>('running-task-wrap'),
    runningTask: byId<HTMLSpanElement>('running-task'),
    pauseBtn: byId<HTMLButtonElement>('pause-btn'),
    resumeBtn: byId<HTMLButtonElement>('resume-btn'),
    stopBtn: byId<HTMLButtonElement>('stop-btn'),
    urlSuggestion: byId<HTMLDivElement>('url-suggestion'),
    urlSuggestionText: byId<HTMLSpanElement>('url-suggestion-text'),
    applySuggestionBtn: byId<HTMLButtonElement>('apply-suggestion-btn'),
    clientSelect: byId<HTMLSelectElement>('client-select'),
    projectSelect: byId<HTMLSelectElement>('project-select'),
    taskSelect: byId<HTMLSelectElement>('task-select'),
    notes: byId<HTMLInputElement>('notes'),
    startBtn: byId<HTMLButtonElement>('start-btn'),
  };

  let client: ApiClient | null = null;
  let projects: ProjectItem[] = [];
  let clients: ClientItem[] = [];
  let activeTimer: TimerRecord | null = null;
  let suggestedProject: ProjectItem | null = null;
  let tickHandle: ReturnType<typeof setInterval> | null = null;
  let loadTasksGeneration = 0;

  let clientPicker: PickerHandle | null = null;
  let projectPicker: PickerHandle | null = null;
  let taskPicker: PickerHandle | null = null;

  const manifestVersion = api.runtime.getManifest?.()?.version ?? '0.1.1';
  if (els.extVersion) els.extVersion.textContent = `v${manifestVersion}`;

  function showMessage(text: string, kind: 'error' | 'success' = 'error'): void {
    els.message.textContent = text;
    els.message.className = kind === 'success' ? 'success' : 'error';
    els.message.classList.remove('hidden');
  }

  function clearMessage(): void {
    els.message.classList.add('hidden');
    els.message.textContent = '';
  }

  function applyTheme(pref: unknown): void {
    const root = document.documentElement;
    if (pref === 'light' || pref === 'dark') {
      root.setAttribute('data-theme', pref);
    } else {
      root.removeAttribute('data-theme');
    }
  }

  function stopTick(): void {
    if (tickHandle !== null) {
      clearInterval(tickHandle);
      tickHandle = null;
    }
  }

  function renderElapsed(): void {
    if (!activeTimer) return;
    els.elapsed.textContent = formatElapsedHhMm(elapsedSecondsFromTimer(activeTimer));
  }

  function showSetupNeeded(): void {
    activeTimer = null;
    stopTick();
    els.idleBanner.classList.add('hidden');
    els.runningView.classList.add('hidden');
    els.idleView.classList.add('hidden');
    els.needSetup.classList.remove('hidden');
  }

  function showRunning(timer: TimerRecord, idleNotified: boolean, needsReview: boolean): void {
    activeTimer = timer;
    els.needSetup.classList.add('hidden');
    els.idleView.classList.add('hidden');
    els.runningView.classList.remove('hidden');
    els.idleBanner.classList.toggle('hidden', !idleNotified || needsReview);

    els.runningProject.textContent =
      timer.project_name ??
      timer.project ??
      timer.client_name ??
      timer.client ??
      (timer.project_id ? `Project #${timer.project_id}` : null) ??
      (timer.client_id ? `Client #${timer.client_id}` : 'Timer');

    const taskName = timer.task_name ?? timer.task;
    if (taskName) {
      els.runningTask.textContent = taskName;
      els.runningTaskWrap.classList.remove('hidden');
    } else {
      els.runningTaskWrap.classList.add('hidden');
    }

    const paused = Boolean(timer.paused || timer.paused_at);
    els.pausedBadge.classList.toggle('hidden', !paused);
    els.pauseBtn.classList.toggle('hidden', paused);
    els.resumeBtn.classList.toggle('hidden', !paused);
    els.elapsed.classList.toggle('is-paused', paused);

    renderElapsed();
    stopTick();
    if (!paused) tickHandle = setInterval(renderElapsed, 1000);
  }

  function showIdle(): void {
    activeTimer = null;
    stopTick();
    els.idleBanner.classList.add('hidden');
    els.needSetup.classList.add('hidden');
    els.runningView.classList.add('hidden');
    els.idleView.classList.remove('hidden');
  }

  function populateClients(): void {
    const previous = els.clientSelect.value;
    els.clientSelect.innerHTML = '';
    const allOpt = document.createElement('option');
    allOpt.value = '';
    allOpt.textContent = 'All clients';
    els.clientSelect.appendChild(allOpt);
    for (const item of clients) {
      const opt = document.createElement('option');
      opt.value = String(item.id);
      opt.textContent = item.name;
      els.clientSelect.appendChild(opt);
    }
    if (previous) els.clientSelect.value = previous;
    clientPicker?.refresh();
  }

  function populateProjects(): void {
    const filterClientId = els.clientSelect.value ? Number(els.clientSelect.value) : null;
    const previous = els.projectSelect.value;
    els.projectSelect.innerHTML = '';
    const promptOpt = document.createElement('option');
    promptOpt.value = '';
    promptOpt.textContent = 'Select a project...';
    els.projectSelect.appendChild(promptOpt);

    const visible = filterClientId
      ? projects.filter((p) => p.client_id === filterClientId)
      : projects;
    for (const project of visible) {
      const opt = document.createElement('option');
      opt.value = String(project.id);
      opt.textContent = project.code ? `${project.name} (${project.code})` : project.name;
      els.projectSelect.appendChild(opt);
    }
    if (previous && visible.some((p) => String(p.id) === previous)) {
      els.projectSelect.value = previous;
    }
    projectPicker?.refresh();
  }

  async function loadTasksForProject(projectId: number | null): Promise<void> {
    const generation = ++loadTasksGeneration;
    els.taskSelect.innerHTML = '';
    const noneOpt = document.createElement('option');
    noneOpt.value = '';
    noneOpt.textContent = '— No task —';
    els.taskSelect.appendChild(noneOpt);
    taskPicker?.refresh();

    if (!client || !projectId) return;
    try {
      const resp = await client.getAllTasks({ project_id: projectId, per_page: 100 });
      if (generation !== loadTasksGeneration) return;
      const tasks: TaskItem[] = (resp.tasks ?? []).filter(
        (task) => !task.status || !CLOSED_TASK_STATUSES.has(task.status.toLowerCase()),
      );
      for (const task of tasks) {
        const opt = document.createElement('option');
        opt.value = String(task.id);
        opt.textContent = task.name;
        els.taskSelect.appendChild(opt);
      }
      taskPicker?.refresh();
    } catch {
      // Non-fatal: user can still start timer without a task.
    }
  }

  async function refreshStatusAndData(): Promise<void> {
    if (!client) {
      showSetupNeeded();
      return;
    }
    try {
      const status = await client.getTimerStatus();
      if (status.active && status.timer) {
        showRunning(
          status.timer,
          Boolean(status.idle_notified || status.timer.idle_notified),
          Boolean(status.needs_review || status.timer.needs_review),
        );
      } else {
        showIdle();
        const [clientsResp, projectsResp, settings] = await Promise.all([
          client.getAllClients({ per_page: 100 }).catch(() => ({ clients: [] as ClientItem[] })),
          client.getAllProjects({ per_page: 100 }).catch(() => ({ projects: [] as ProjectItem[] })),
          api.storage.local.get(['suggest_from_tab']),
        ]);
        clients = clientsResp.clients ?? [];
        projects = projectsResp.projects ?? [];
        populateClients();
        populateProjects();
        if (settings.suggest_from_tab) {
          try {
            const tabs = await api.tabs.query({ active: true, currentWindow: true });
            const url = tabs[0]?.url;
            suggestedProject = suggestProjectFromUrl(url, projects);
            if (suggestedProject) {
              els.urlSuggestionText.textContent = `Match: ${suggestedProject.name}`;
              els.urlSuggestion.classList.remove('hidden');
            } else {
              els.urlSuggestion.classList.add('hidden');
            }
          } catch {
            els.urlSuggestion.classList.add('hidden');
          }
        }
      }
      void api.runtime.sendMessage({ type: 'refresh_timer' }).catch(() => undefined);
    } catch (error) {
      if (error instanceof TwbApiError && error.status === 401) {
        showSetupNeeded();
        showMessage('Session expired. Sign in again in Settings.');
        return;
      }
      showMessage(error instanceof Error ? error.message : 'Failed to load timer state.');
    }
  }

  clientPicker = enhanceSelect(els.clientSelect, {
    kind: 'client',
    canCreate: true,
    onCreate: async (name) => {
      if (!client) return;
      try {
        const res = await client.createClient({ name });
        if (res.client) {
          clients.push(res.client);
          populateClients();
          els.clientSelect.value = String(res.client.id);
          clientPicker?.refresh();
          populateProjects();
          void loadTasksForProject(els.projectSelect.value ? Number(els.projectSelect.value) : null);
        }
      } catch (error) {
        showMessage(error instanceof Error ? error.message : 'Could not create client.');
      }
    },
  });

  projectPicker = enhanceSelect(els.projectSelect, {
    kind: 'project',
    canCreate: true,
    onCreate: async (name) => {
      if (!client) return;
      try {
        const clientId = els.clientSelect.value ? Number(els.clientSelect.value) : null;
        const res = await client.createProject({ name, clientId });
        if (res.project) {
          projects.push(res.project);
          populateProjects();
          els.projectSelect.value = String(res.project.id);
          projectPicker?.refresh();
          void loadTasksForProject(res.project.id);
        }
      } catch (error) {
        showMessage(error instanceof Error ? error.message : 'Could not create project.');
      }
    },
  });

  taskPicker = enhanceSelect(els.taskSelect, {
    kind: 'task',
    canCreate: true,
    canCreateGuard: () => Boolean(els.projectSelect.value),
    canCreateGuardHint: 'Select a project first',
    onCreate: async (name) => {
      if (!client || !els.projectSelect.value) return;
      try {
        const projectId = Number(els.projectSelect.value);
        const res = await client.createTask({ name, projectId });
        if (res.task) {
          await loadTasksForProject(projectId);
          els.taskSelect.value = String(res.task.id);
          taskPicker?.refresh();
        }
      } catch (error) {
        showMessage(error instanceof Error ? error.message : 'Could not create task.');
      }
    },
  });

  els.clientSelect.addEventListener('change', () => {
    populateProjects();
    void loadTasksForProject(els.projectSelect.value ? Number(els.projectSelect.value) : null);
  });

  els.projectSelect.addEventListener('change', () => {
    void loadTasksForProject(els.projectSelect.value ? Number(els.projectSelect.value) : null);
  });

  els.applySuggestionBtn.addEventListener('click', () => {
    if (!suggestedProject) return;
    els.clientSelect.value = suggestedProject.client_id ? String(suggestedProject.client_id) : '';
    clientPicker?.refresh();
    populateProjects();
    els.projectSelect.value = String(suggestedProject.id);
    projectPicker?.refresh();
    void loadTasksForProject(suggestedProject.id);
    els.urlSuggestion.classList.add('hidden');
  });

  els.startBtn.addEventListener('click', () => {
    clearMessage();
    if (!client) return;
    const projectId = els.projectSelect.value ? Number(els.projectSelect.value) : null;
    if (!projectId) {
      showMessage('Select a project to start a timer.');
      return;
    }
    const taskId = els.taskSelect.value ? Number(els.taskSelect.value) : null;
    const notes = els.notes.value.trim();
    els.startBtn.disabled = true;
    void client
      .startTimer({ projectId, taskId, notes })
      .then(() => {
        els.notes.value = '';
        return refreshStatusAndData();
      })
      .catch((error: unknown) => showMessage(error instanceof Error ? error.message : 'Could not start timer.'))
      .finally(() => {
        els.startBtn.disabled = false;
      });
  });

  els.pauseBtn.addEventListener('click', () => {
    clearMessage();
    if (!client) return;
    els.pauseBtn.disabled = true;
    void client
      .pauseTimer()
      .then(() => refreshStatusAndData())
      .catch((error: unknown) => showMessage(error instanceof Error ? error.message : 'Could not pause timer.'))
      .finally(() => {
        els.pauseBtn.disabled = false;
      });
  });

  els.resumeBtn.addEventListener('click', () => {
    clearMessage();
    if (!client) return;
    els.resumeBtn.disabled = true;
    void client
      .resumeTimer()
      .then(() => refreshStatusAndData())
      .catch((error: unknown) => showMessage(error instanceof Error ? error.message : 'Could not resume timer.'))
      .finally(() => {
        els.resumeBtn.disabled = false;
      });
  });

  els.stopBtn.addEventListener('click', () => {
    clearMessage();
    if (!client) return;
    els.stopBtn.disabled = true;
    void client
      .stopTimer()
      .then(() => refreshStatusAndData())
      .catch((error: unknown) => showMessage(error instanceof Error ? error.message : 'Could not stop timer.'))
      .finally(() => {
        els.stopBtn.disabled = false;
      });
  });

  const answerIdle = (answer: 'yes' | 'stop'): void => {
    els.idleYesBtn.disabled = true;
    els.idleStopBtn.disabled = true;
    void api.runtime
      .sendMessage({ type: 'idle_response', answer })
      .then(() => refreshStatusAndData())
      .catch((error: unknown) => showMessage(error instanceof Error ? error.message : 'Could not send answer.'))
      .finally(() => {
        els.idleYesBtn.disabled = false;
        els.idleStopBtn.disabled = false;
      });
  };

  els.idleYesBtn.addEventListener('click', () => answerIdle('yes'));
  els.idleStopBtn.addEventListener('click', () => answerIdle('stop'));

  const openOptions = (): void => {
    void api.runtime.openOptionsPage();
  };
  els.goSettings.addEventListener('click', openOptions);
  els.openOptions.addEventListener('click', (event) => {
    event.preventDefault();
    openOptions();
  });

  void api.storage.local.get(['server_url', 'api_token', 'logged_out', 'theme_pref']).then((data) => {
    applyTheme(data.theme_pref);
    const serverUrl = typeof data.server_url === 'string' ? data.server_url : '';
    const token = typeof data.api_token === 'string' ? data.api_token : '';
    if (!serverUrl || !token || data.logged_out) {
      showSetupNeeded();
      return;
    }
    client = new ApiClient(serverUrl, token, { fetchImpl });
    try {
      api.runtime.connect({ name: 'popup-keepalive' });
    } catch {
      // ignore in unit tests
    }
    void refreshStatusAndData();
  });
}

const runtimeApi = tryGetExtensionApi();
if (runtimeApi && typeof document !== 'undefined' && document.getElementById('running-view')) {
  initPopup(runtimeApi);
}
