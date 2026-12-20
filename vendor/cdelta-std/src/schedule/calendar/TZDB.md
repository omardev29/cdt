# IANA time zone data

`tzdb.bin` contains UTC offset transitions and zone aliases from IANA tzdb
2026c for 1970 through 2100, inclusive. The IANA distribution is in the
public domain. The binary groups aliases with the same transition history.

Source distribution: https://www.iana.org/time-zones

Regenerate after installing the intended version of tzdata and its
corresponding `zdump`. The output embeds the version from `tzdata.zi`.
The generator reads compiled TZif files for canonical zones and resolves
aliases through the links in `tzdata.zi`. Missing canonical data and invalid
links fail generation. Installations can omit the compiled alias files.

```sh
rustc --edition 2024 tools/update-tzdb.rs -o /tmp/cdelta-update-tzdb
/tmp/cdelta-update-tzdb
```

To use another installation, pass its source index and compiled zone
directory together.

```sh
/tmp/cdelta-update-tzdb /path/to/zoneinfo/tzdata.zi /path/to/zoneinfo
```
