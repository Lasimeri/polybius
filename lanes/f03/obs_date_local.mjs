// Observes Date.parse of zone-less date-times (local time); the zone of the machine is printed.
console.log("offset minutes:", new Date().getTimezoneOffset());
for (const s of ["2024-01-01T10:00:00", "2024-01-01 10:00:00", "2024-01-01T10:00", "2024-01-01", "Tue Nov 15 08:12:31 1994"]) {
  console.log(JSON.stringify(s), Date.parse(s));
}
