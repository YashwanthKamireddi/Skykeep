/**
 * The same day and time `months` earlier, in this computer's own time, kept inside its month: a
 * month before 31 March is 28 February. `setMonth` alone carries the days February lacks into
 * March, so "older than a month" on the 31st took in what was done 29 days ago.
 */
export function monthsBefore(now: Date, months: number): Date {
  const at = new Date(now);
  at.setDate(1);
  at.setMonth(at.getMonth() - months);
  const last = new Date(at.getFullYear(), at.getMonth() + 1, 0).getDate();
  at.setDate(Math.min(now.getDate(), last));
  // The clock again: the 1st may have had none at this hour, on a day the clocks change.
  at.setHours(now.getHours(), now.getMinutes(), now.getSeconds(), now.getMilliseconds());
  return at;
}
