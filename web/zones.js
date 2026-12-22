// Training zones for the HUD and the main window: colour only, like a bike computer.
// Power uses Zwift's six zones (% of FTP); heart rate five zones (% of max HR).
(() => {
  // Upper bound (exclusive) of each zone as a fraction of FTP / max HR.
  const POWER_LIMITS = [0.6, 0.76, 0.9, 1.05, 1.19, Infinity];
  const HR_LIMITS = [0.6, 0.7, 0.8, 0.9, Infinity];
  const POWER_COLORS = ["#a7b1bc", "#3f8ff0", "#45c46a", "#f5c631", "#f58a24", "#ef4444"];
  const HR_COLORS = ["#a7b1bc", "#3f8ff0", "#45c46a", "#f58a24", "#ef4444"];

  const zone = (value, reference, limits) => {
    if (!(reference > 0) || !Number.isFinite(value) || value < 0) return null;
    const ratio = value / reference;
    return limits.findIndex((limit) => ratio < limit) + 1;
  };

  // 1–6, or null without an FTP.
  const powerZone = (watts, ftp) => zone(watts, ftp, POWER_LIMITS);
  // 1–5, or null without a max HR or a reading.
  const hrZone = (bpm, maxHr) => (bpm > 0 ? zone(bpm, maxHr, HR_LIMITS) : null);
  const powerColor = (z) => (z ? POWER_COLORS[z - 1] : null);
  const hrColor = (z) => (z ? HR_COLORS[z - 1] : null);

  // Average over the last `seconds`, so the colour does not flicker packet to packet.
  function createSmoother(seconds = 3) {
    let samples = [];
    return (value, time) => {
      if (!Number.isFinite(value)) {
        samples = [];
        return null;
      }
      samples.push([time, value]);
      samples = samples.filter(([t]) => time - t < seconds && t <= time);
      return samples.reduce((sum, [, v]) => sum + v, 0) / samples.length;
    };
  }

  const api = { powerZone, hrZone, powerColor, hrColor, createSmoother, POWER_COLORS, HR_COLORS };
  if (typeof module !== "undefined") module.exports = api;
  else window.trainerShiftZones = api;
})();
