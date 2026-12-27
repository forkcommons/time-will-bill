/**
 * Lightweight desktop notification dispatcher (native Notification API fallback).
 */

export function notifyDesktop(title: string, body: string): void {
  if (typeof Notification === 'undefined') return;
  if (Notification.permission === 'granted') {
    new Notification(title, { body });
  }
}
