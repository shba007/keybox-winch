<script lang="ts">
  import { onMount } from "svelte";
  import ControlView from "./lib/ControlView.svelte";
  import UnlockView from "./lib/UnlockView.svelte";
  import type { SystemStatus } from "./lib/types";

  let status = $state<SystemStatus>({
    unlocked: false,
    session_remaining_s: 0,
    motor_state: "idle",
    motor_remaining_s: 0,
  });

  let busy = $state(false);
  let error = $state("");

  async function refreshStatus() {
    try {
      const res = await fetch("/api/status");
      if (res.ok) {
        status = (await res.json()) as SystemStatus;
      }
    } catch {
      // Ignore transient poll errors while on local AP
    }
  }

  async function handleUnlock(code: string) {
    busy = true;
    error = "";
    try {
      const res = await fetch("/api/unlock", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ code }),
      });
      if (!res.ok) {
        const msg = await res.text();
        error = msg || "Invalid access code.";
        return;
      }
      status = (await res.json()) as SystemStatus;
    } catch {
      error = "Unable to reach device.";
    } finally {
      busy = false;
    }
  }

  async function handleAction(action: "lower" | "stop" | "raise" | "lock") {
    busy = true;
    error = "";
    try {
      const res = await fetch(`/api/${action}`, { method: "POST" });
      if (!res.ok) {
        const msg = await res.text();
        error = msg || "Action failed.";
        await refreshStatus();
        return;
      }
      status = (await res.json()) as SystemStatus;
    } catch {
      error = "Connection lost.";
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void refreshStatus();
    const timer = setInterval(() => {
      void refreshStatus();
    }, 1000);
    return () => clearInterval(timer);
  });
</script>

<main class="flex min-h-screen items-center justify-center bg-[#f7f6f3] px-4 py-8">
  {#if status.unlocked}
    <ControlView {status} {busy} {error} onAction={handleAction} />
  {:else}
    <UnlockView {busy} {error} onUnlock={handleUnlock} />
  {/if}
  <a class="fixed bottom-3 text-xs text-stone-400 hover:text-stone-600" href="/admin">Device admin</a>
</main>
