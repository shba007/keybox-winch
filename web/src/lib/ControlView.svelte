<script lang="ts">
  import type { MotorState, SystemStatus } from "./types";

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

  const statusMeta = $derived.by(() => {
    const map: Record<
      MotorState,
      { label: string; pillClass: string; hint: string; basketY: number; accent: string }
    > = {
      idle: {
        label: "Ready",
        pillClass: "bg-[#edf3ec] text-[#0f7b6c]",
        hint: "Tap Lower to bring the basket down.",
        basketY: 54,
        accent: "#37352f",
      },
      lowering: {
        label: `Lowering · ${status.motor_remaining_s}s`,
        pillClass: "bg-[#fbf3db] text-[#d9730d]",
        hint: "Tap Stop when the basket reaches you.",
        basketY: 118,
        accent: "#d9730d",
      },
      stopped: {
        label: "Paused",
        pillClass: "bg-[#f1f1ef] text-[#37352f]",
        hint: "Take or place the key, then tap Raise.",
        basketY: 132,
        accent: "#37352f",
      },
      raising: {
        label: `Raising · ${status.motor_remaining_s}s`,
        pillClass: "bg-[#e7f3f8] text-[#2383e2]",
        hint: "Returning to balcony. Auto-stops at top.",
        basketY: 66,
        accent: "#2383e2",
      },
    };
    return map[status.motor_state];
  });

  const isMoving = $derived(
    status.motor_state === "lowering" || status.motor_state === "raising",
  );
</script>

<div class="w-full max-w-sm rounded-xl border border-[#e9e9e7] bg-[#ffffff] p-6 shadow-[0_1px_3px_rgba(0,0,0,0.04)] sm:p-7">
  <!-- Header -->
  <div class="mb-5 flex items-center justify-between">
    <div class="flex items-center gap-2.5">
      <div class="flex h-8 w-8 items-center justify-center rounded-lg border border-[#e9e9e7] bg-[#f7f6f3] text-[#37352f]">
        <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="7.5" cy="15.5" r="4.5" />
          <path d="m21 2-9.6 9.6" />
          <path d="m15.5 7.5 3 3L22 7l-3-3" />
        </svg>
      </div>
      <div>
        <h1 class="text-base font-semibold tracking-tight text-[#37352f]">Keybox Winch</h1>
        <p class="font-mono text-xs text-[#787774]">
          Session {formatTime(status.session_remaining_s)}
        </p>
      </div>
    </div>

    <div class="flex items-center gap-2">
      <span class="rounded-full px-2.5 py-0.5 text-[11px] font-medium {statusMeta.pillClass}">
        {statusMeta.label}
      </span>
      <button
        type="button"
        disabled={busy}
        onclick={() => onAction("lock")}
        class="rounded-md border border-[#e9e9e7] bg-[#ffffff] px-2 py-1 text-xs font-medium text-[#787774] transition-colors hover:bg-[#f1f1ef] hover:text-[#37352f]"
      >
        Lock
      </button>
    </div>
  </div>

  <!-- Minimal Animated Pulley & Basket Visualization -->
  <div class="mb-5 rounded-lg border border-[#e9e9e7] bg-[#f7f6f3] px-4 py-3">
    <svg
      viewBox="0 0 280 176"
      class="h-40 w-full select-none"
      role="img"
      aria-label="Pulley and basket position"
    >
      <!-- Balcony & Ground Reference Lines -->
      <line x1="16" y1="26" x2="108" y2="26" stroke="#d3d1cb" stroke-width="2" stroke-linecap="round" />
      <text x="16" y="18" class="fill-[#787774] text-[10px] font-medium">Balcony</text>

      <line x1="16" y1="162" x2="264" y2="162" stroke="#d3d1cb" stroke-width="1.5" stroke-linecap="round" />
      <text x="16" y="154" class="fill-[#787774] text-[10px] font-medium">Ground</text>

      <!-- Pulley Mount Arm -->
      <path d="M 108 26 L 160 26" stroke="#9b9a97" stroke-width="2.5" stroke-linecap="round" />

      <!-- Rotating Pulley Wheel -->
      <g
        style="transform-origin: 170px 26px;"
        class={status.motor_state === "lowering"
          ? "animate-pulley-cw"
          : status.motor_state === "raising"
            ? "animate-pulley-ccw"
            : ""}
      >
        <circle
          cx="170"
          cy="26"
          r="12"
          fill="#ffffff"
          stroke={statusMeta.accent}
          stroke-width="2"
        />
        <line x1="170" y1="15" x2="170" y2="37" stroke="#d3d1cb" stroke-width="1.4" />
        <line x1="159" y1="26" x2="181" y2="26" stroke="#d3d1cb" stroke-width="1.4" />
        <circle cx="170" cy="26" r="3" fill={statusMeta.accent} />
      </g>

      <!-- Moving Cord -->
      <line
        x1="170"
        y1="38"
        x2="170"
        y2={statusMeta.basketY}
        stroke="#787774"
        stroke-width="1.6"
        class="transition-all duration-700 ease-in-out"
      />

      <!-- Animated Basket -->
      <g
        style="transform: translateY({statusMeta.basketY}px);"
        class="transition-transform duration-700 ease-in-out"
      >
        <!-- Handle -->
        <path d="M 154 0 L 170 -6 L 186 0" fill="none" stroke="#9b9a97" stroke-width="1.4" />
        <!-- Basket Body -->
        <rect
          x="148"
          y="0"
          width="44"
          height="26"
          rx="5"
          fill="#ffffff"
          stroke={statusMeta.accent}
          stroke-width="1.6"
        />
        <!-- Key Icon inside Basket -->
        <circle cx="163" cy="13" r="3.5" fill="none" stroke="#d9730d" stroke-width="1.5" />
        <path d="M 166.5 13 L 179 13 M 175 13 L 175 16 M 178 13 L 178 16" stroke="#d9730d" stroke-width="1.5" stroke-linecap="round" />
      </g>

      <!-- Subtle Direction Indicator -->
      {#if status.motor_state === "lowering"}
        <path
          d="M 212 72 L 212 104 M 206 98 L 212 104 L 218 98"
          fill="none"
          stroke="#d9730d"
          stroke-width="1.8"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {:else if status.motor_state === "raising"}
        <path
          d="M 212 104 L 212 72 M 206 78 L 212 72 L 218 78"
          fill="none"
          stroke="#2383e2"
          stroke-width="1.8"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {/if}
    </svg>
  </div>

  {#if error}
    <div class="mb-4 rounded-lg bg-[#fdebec] px-3 py-2 text-xs font-medium text-[#e03e3e]">
      {error}
    </div>
  {/if}

  <!-- Primary Controls -->
  <div class="space-y-2.5">
    <div class="grid grid-cols-2 gap-2.5">
      <button
        type="button"
        disabled={busy || status.motor_state === "lowering"}
        onclick={() => onAction("lower")}
        class="flex items-center justify-center gap-2 rounded-lg border px-4 py-3 text-sm font-medium transition-colors {status.motor_state ===
        'lowering'
          ? 'border-[#d9730d] bg-[#fbf3db] text-[#d9730d]'
          : 'border-[#e9e9e7] bg-[#ffffff] text-[#37352f] hover:bg-[#f7f6f3]'} disabled:opacity-60"
      >
        <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M12 5v14" />
          <path d="m19 12-7 7-7-7" />
        </svg>
        Lower
      </button>

      <button
        type="button"
        disabled={busy || status.motor_state === "raising"}
        onclick={() => onAction("raise")}
        class="flex items-center justify-center gap-2 rounded-lg border px-4 py-3 text-sm font-medium transition-colors {status.motor_state ===
        'raising'
          ? 'border-[#2383e2] bg-[#e7f3f8] text-[#2383e2]'
          : 'border-[#e9e9e7] bg-[#ffffff] text-[#37352f] hover:bg-[#f7f6f3]'} disabled:opacity-60"
      >
        <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M12 19V5" />
          <path d="m5 12 7-7 7 7" />
        </svg>
        Raise
      </button>
    </div>

    <button
      type="button"
      disabled={busy}
      onclick={() => onAction("stop")}
      class="flex w-full items-center justify-center gap-2 rounded-lg px-4 py-3.5 text-sm font-semibold transition-colors {isMoving
        ? 'bg-[#e03e3e] text-[#ffffff] hover:opacity-90'
        : 'bg-[#37352f] text-[#ffffff] hover:opacity-90'} disabled:opacity-50"
    >
      <svg class="h-4 w-4" viewBox="0 0 24 24" fill="currentColor">
        <rect x="6" y="6" width="12" height="12" rx="2" />
      </svg>
      Stop
    </button>
  </div>

  <p class="mt-4 text-center text-xs text-[#787774]">
    {statusMeta.hint}
  </p>
</div>
