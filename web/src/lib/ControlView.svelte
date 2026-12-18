<script lang="ts">
  import type { SystemStatus } from "./types";
  import WinchScene from "./WinchScene.svelte";
  import { winch } from "./winch.svelte";

  let {
    status,
    busy = false,
    error = "",
    onAction,
  }: {
    status: SystemStatus;
    busy?: boolean;
    error?: string;
    onAction: (action: "lower" | "stop" | "raise" | "lock") => void;
  } = $props();

  function formatTime(secs: number): string {
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${s.toString().padStart(2, "0")}`;
  }

  const moving = $derived(status.motor_state === "lowering" || status.motor_state === "raising");
  // The session lasts 120 s; show what is left as a thin ring around the lock button.
  const calibrating = $derived(winch.mode !== "off");

  let calError = $state("");

  // Mirror the board's depth and calibration (it keeps them in its flash).
  $effect(() => {
    winch.sync(status);
  });

  async function mark() {
    calError = "";
    try {
      if (winch.mode === "top") await winch.markTop();
      else await winch.markBottom();
    } catch (e) {
      calError = e instanceof Error ? e.message : "Calibration failed.";
    }
  }

  const ring = $derived(Math.min(1, status.session_remaining_s / 120));
</script>

<div class="w-full max-w-[360px]">
  <div class="flex items-center justify-between px-1">
    <span class="text-[11px] font-medium tracking-[0.38em] text-white/50">KEYBOX</span>
    <button
      type="button"
      onclick={() => (calibrating ? void winch.cancel() : winch.startCalibration())}
      class="ml-auto mr-4 flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[10px] tracking-[0.2em] transition-colors {calibrating
        ? 'border-white/60 text-white'
        : 'border-white/10 text-white/40 hover:text-white'}"
      title="Calibrate the depth estimate"
    >
      <svg class="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 3v18M5 8l7-5 7 5M5 16l7 5 7-5" /></svg>
      CAL
    </button>
    <button
      type="button"
      disabled={busy}
      onclick={() => onAction("lock")}
      class="group flex items-center gap-2 text-[11px] tracking-[0.2em] text-white/40 transition-colors hover:text-white disabled:opacity-40"
      title="Lock the session"
    >
      <span class="font-mono">{formatTime(status.session_remaining_s)}</span>
      <span class="relative grid h-8 w-8 place-items-center">
        <svg class="absolute inset-0 -rotate-90" viewBox="0 0 32 32">
          <circle cx="16" cy="16" r="14" fill="none" stroke="white" stroke-opacity="0.1" />
          <circle cx="16" cy="16" r="14" fill="none" stroke="currentColor" stroke-linecap="round" pathLength="1" stroke-dasharray="{ring} 1" />
        </svg>
        <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
          <rect x="5" y="11" width="14" height="9" rx="2" />
          <path d="M8 11V8a4 4 0 0 1 8 0v3" />
        </svg>
      </span>
    </button>
  </div>

  <WinchScene motorState={status.motor_state} remainingS={status.motor_remaining_s} />

  {#if error || calError}
    <div class="mt-4 text-center text-xs tracking-wide text-white/70">{error || calError}</div>
  {/if}

  <div class="mt-6 flex items-center justify-center gap-5">
    {#each [
      { id: "lower", label: "LOWER", on: status.motor_state === "lowering", color: "#ffffff", path: "M12 5v14m7-7-7 7-7-7" },
      { id: "stop", label: "STOP", on: false, color: "#ffffff", path: "" },
      { id: "raise", label: "RAISE", on: status.motor_state === "raising", color: "#ffffff", path: "M12 19V5m-7 7 7-7 7 7" },
    ] as b (b.id)}
      {@const big = b.id === "stop"}
      <div class="flex flex-col items-center gap-2">
        <button
          type="button"
          disabled={busy || (b.id !== "stop" && b.on)}
          onclick={() => onAction(b.id as "lower" | "stop" | "raise")}
          aria-label={b.label}
          class="grid place-items-center rounded-full border backdrop-blur transition-all duration-200 active:scale-95 disabled:opacity-60 {big
            ? 'h-[88px] w-[88px]'
            : 'h-[68px] w-[68px]'}"
          style="color: {b.color}; border-color: {b.on || (big && moving) ? b.color : 'rgba(255,255,255,0.12)'}; background: {b.on || (big && moving)
            ? `color-mix(in srgb, ${b.color} 14%, transparent)`
            : 'rgba(255,255,255,0.03)'}; box-shadow: {b.on || (big && moving) ? `0 0 28px -4px ${b.color}` : 'none'}"
        >
          {#if big}
            <svg class="h-6 w-6" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2.5" /></svg>
          {:else}
            <svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d={b.path} /></svg>
          {/if}
        </button>
        <span class="text-[10px] tracking-[0.3em] text-white/35">{b.label}</span>
      </div>
    {/each}
  </div>

  {#if calibrating}
    <div class="mt-7 flex items-center justify-center gap-3">
      <button
        type="button"
        disabled={busy || (winch.mode === "bottom" && !winch.canMarkBottom)}
        onclick={mark}
        class="rounded-full border border-white/70 bg-white/10 px-6 py-2.5 text-[11px] font-medium tracking-[0.3em] text-white transition-all active:scale-95 disabled:opacity-30"
      >
        {winch.mode === "top" ? "SET TOP" : "SET BOTTOM"}
      </button>
      <button type="button" onclick={() => void winch.cancel()} class="px-3 py-2.5 text-[11px] tracking-[0.3em] text-white/40 hover:text-white">
        CANCEL
      </button>
    </div>
  {/if}
</div>
