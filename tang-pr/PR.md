# PR 1: standalone-log-client-address

Title: Log the client address in standalone mode

    With --listen every log line starts with "<unknown>":

        <unknown> GET /adv => 200 (../src/tangd.c:102)

    http.c takes the address from REMOTE_ADDR. systemd sets it for each
    connection, in standalone mode nobody does. This sets it from
    getpeername() in the child:

        192.0.2.10 GET /adv => 200 (../src/tangd.c:102)

    The new test fails without the change.

# PR 2: standalone-sigterm

Title: Exit on SIGTERM and SIGINT in standalone mode

    In a container tangd --listen runs as PID 1. The kernel does not apply
    the default action of SIGTERM to PID 1, so "podman stop" waits for its
    timeout (10 seconds by default) and then kills tangd.

    To reproduce:

        podman run --rm -d --name tang IMAGE tangd --listen /var/db/tang
        time podman stop tang

    This adds a handler that exits. There is no state to save.

    The exit status after SIGTERM is now 0, it was 143. The new test checks
    that, so it does not need a container.
