"""header_probe.py candidates: stage2-gaps-n (loaded by spec/tools/header_probe.py, header_probe.d/README.md)."""


def candidates():
    """(ordinary names, tag names) this family adds to the probe's candidates."""
    # HEADERS-STAGE2-GAPS-N: systemd's quotactl calls (quotactl(2)'s command word QCMD), probed so that its
    # visibility.tsv row is measured in every configuration.
    return ["QCMD"], ()
