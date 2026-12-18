<script lang="ts">
  import type { MotorState } from "./types";
  import { winch } from "./winch.svelte";

  let { motorState, remainingS }: { motorState: MotorState; remainingS: number } = $props();

  const LOOK: Record<MotorState, { color: string; label: string }> = {
    idle: { color: "#d4d4d4", label: "READY" },
    lowering: { color: "#ffffff", label: "LOWERING" },
    stopped: { color: "#8a8a8a", label: "PAUSED" },
    raising: { color: "#ffffff", label: "RAISING" },
  };

  const position = $derived(winch.position);

  $effect(() => {
    winch.motor = motorState;
  });

  // Between status polls (1 s) advance the depth locally so the basket moves smoothly.
  $effect(() => {
    let last = performance.now();
    let frame = requestAnimationFrame(function tick(now: number) {
      const dt = Math.min(0.25, (now - last) / 1000);
      last = now;
      winch.tick(dt);
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });

  const look = $derived(LOOK[motorState]);
  const moving = $derived(motorState === "lowering" || motorState === "raising");

  // Scene geometry (viewBox 300 x 400).
  const TOP = 92;
  const BOTTOM = 336;
  const y = $derived(TOP + (position / 100) * (BOTTOM - TOP));
  const ticks = Array.from({ length: 11 }, (_, i) => i * 10);
  const spin = $derived(position * 7.2); // degrees; the rope unwinds off the wheel
</script>

<div class="relative mx-auto w-full max-w-[340px] select-none" style="color: {look.color}">
  <svg viewBox="0 0 300 400" class="block w-full" role="img" aria-label="Basket depth {Math.round(position)} percent">
    <defs>
      <linearGradient id="rail" gradientUnits="userSpaceOnUse" x1="0" y1="72" x2="0" y2="340">
        <stop offset="0" stop-color="currentColor" stop-opacity="0.9" />
        <stop offset="1" stop-color="currentColor" stop-opacity="0.08" />
      </linearGradient>
      <radialGradient id="halo" cx="0.5" cy="0.5" r="0.5">
        <stop offset="0" stop-color="currentColor" stop-opacity="0.16" />
        <stop offset="1" stop-color="currentColor" stop-opacity="0" />
      </radialGradient>
      <filter id="glow" x="-50%" y="-50%" width="200%" height="200%">
        <feGaussianBlur stdDeviation="3" result="b" />
        <feMerge><feMergeNode in="b" /><feMergeNode in="SourceGraphic" /></feMerge>
      </filter>
    </defs>

    <!-- depth ruler -->
    <g stroke="#ffffff" stroke-opacity="0.16" stroke-width="1">
      {#each ticks as t (t)}
        {@const ty = TOP + (t / 100) * (BOTTOM - TOP)}
        <line x1={t % 50 === 0 ? 196 : 206} y1={ty} x2="216" y2={ty} />
      {/each}
    </g>
    <g fill="#ffffff" fill-opacity="0.32" font-size="9" letter-spacing="1.5" font-family="ui-monospace, Consolas, monospace">
      <text x="224" y={TOP + 3}>0</text>
      <text x="224" y={(TOP + BOTTOM) / 2 + 3}>50</text>
      <text x="224" y={BOTTOM + 3}>100</text>
    </g>

    <!-- ground -->
    <line x1="40" y1={BOTTOM + 34} x2="260" y2={BOTTOM + 34} stroke="#ffffff" stroke-opacity="0.14" stroke-dasharray="2 6" />

    <!-- halo + pulley -->
    <circle cx="150" cy="46" r="62" fill="url(#halo)" opacity={moving ? 1 : 0.45} style="transition: opacity 0.6s" />
    <g transform="translate(150 46)">
      <circle r="26" fill="#05070b" stroke="currentColor" stroke-width="1.5" filter="url(#glow)" />
      <g transform="rotate({spin})" stroke="currentColor" stroke-opacity="0.55" stroke-width="1.5" stroke-linecap="round">
        {#each [0, 60, 120, 180, 240, 300] as a (a)}
          <line x1="0" y1="-8" x2="0" y2="-21" transform="rotate({a})" />
        {/each}
        <circle cx="0" cy="-21" r="2.4" fill="currentColor" stroke="none" />
      </g>
      <circle r="5" fill="currentColor" />
    </g>

    <!-- rope: fades toward the basket, glows while moving -->
    <line x1="150" y1="72" x2="150" y2={y} stroke="url(#rail)" stroke-width={moving ? 2 : 1.25} style="transition: stroke-width 0.3s" />

    <!-- basket -->
    <g transform="translate(150 {y})" filter={moving ? "url(#glow)" : undefined}>
      <path d="M-14 0 L0 -10 L14 0" fill="none" stroke="currentColor" stroke-opacity="0.7" stroke-width="1.25" />
      <rect x="-30" y="0" width="60" height="40" rx="12" fill="#0a0f17" fill-opacity="0.85" stroke="currentColor" stroke-width="1.5" />
      <rect x="-30" y="0" width="60" height="40" rx="12" fill="currentColor" fill-opacity="0.07" />
      <!-- key -->
      <g transform="translate(0 20)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="-11" cy="0" r="5" />
        <path d="M-6 0 H14 M9 0 V5 M14 0 V4" />
      </g>
    </g>
  </svg>

  <!-- readout -->
  <div class="-mt-2 text-center">
    <div class="text-[11px] font-medium tracking-[0.32em]">
      {winch.mode === "off" ? look.label : `CALIBRATION ${winch.mode === "top" ? "1/2" : "2/2"}`}{#if moving}<span class="text-white/40"> · {remainingS}S</span>{/if}
    </div>
    <div class="mt-1 flex items-start justify-center font-extralight text-white tabular-nums">
      {#if winch.mode === "top"}
        <span class="text-[64px] leading-none">TOP</span>
      {:else if winch.mode === "bottom"}
        <span class="text-[64px] leading-none">{winch.calS.toFixed(1)}</span>
        <span class="mt-1 text-xl text-white/40">s</span>
      {:else}
        <span class="text-[64px] leading-none">{Math.round(position)}</span>
        <span class="mt-1 text-xl text-white/40">%</span>
      {/if}
    </div>
    <div class="mt-1 text-[10px] tracking-[0.28em] text-white/30">
      {winch.mode === "top" ? "RAISE THE BASKET TO THE TOP" : winch.mode === "bottom" ? "LOWER IT TO THE GROUND" : "ESTIMATED DEPTH"}
    </div>
  </div>
</div>
