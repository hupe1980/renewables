# Security policy

renewables computes from weather data and plant parameters that often come from outside
sources. These are bugs, and some are security bugs:

- a panic on any input (physics functions must never panic; only constructors may refuse);
- a finite, plausible-looking number where an input was NaN (NaN must come out);
- AC power above the inverter rating or the export limit, or below zero;
- a settlement-grade value that changes without a major version.

Please report one that could mislead a dispatch, a curtailment or a settlement privately.

## Reporting

Report vulnerabilities through
[GitHub security advisories](https://github.com/hupe1980/renewables/security/advisories/new)
rather than a public issue. Include the inputs if you can.

## Supported versions

Until 1.0, only the latest release receives fixes.
