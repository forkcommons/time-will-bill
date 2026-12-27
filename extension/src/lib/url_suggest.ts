/**
 * Suggest a project from the active tab URL without content scripts.
 * Matches project name / code tokens against the URL hostname and path.
 */

export interface SuggestibleProject {
  id: number;
  name?: string | null;
  code?: string | null;
}

function tokensFromProject(project: SuggestibleProject): string[] {
  const parts: string[] = [];
  if (project.name) parts.push(project.name);
  if (project.code) parts.push(project.code);
  return parts
    .flatMap((part) => part.toLowerCase().split(/[^a-z0-9]+/g))
    .filter((token) => token.length >= 3);
}

export function suggestProjectFromUrl<T extends SuggestibleProject>(
  url: string | null | undefined,
  projects: readonly T[],
): T | null {
  if (!url || projects.length === 0) return null;
  let haystack = '';
  try {
    const parsed = new URL(url);
    haystack = `${parsed.hostname}${parsed.pathname}`.toLowerCase();
  } catch {
    haystack = url.toLowerCase();
  }

  const urlTokens = new Set(haystack.split(/[^a-z0-9]+/g).filter((token) => token.length >= 3));
  if (urlTokens.size === 0) return null;

  let best: T | null = null;
  let bestScore = 0;
  for (const project of projects) {
    const tokens = tokensFromProject(project);
    if (tokens.length === 0) continue;
    let score = 0;
    for (const token of tokens) {
      if (urlTokens.has(token)) score += token.length;
    }
    if (score > bestScore) {
      bestScore = score;
      best = project;
    }
  }
  return best;
}
