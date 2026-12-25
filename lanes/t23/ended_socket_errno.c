/* Lane t23 run 54, item 2: what a blocking client hears on 127.0.0.1 from a peer that has closed or
 * reset the connection BEFORE the client writes, and from one that resets after it has read.
 * Run: tcc -Wall -Werror -run lanes/t23/ended_socket_errno.c
 * One line per case: the answer of the first write and of the read behind it. Every wait has a limit
 * of 2 seconds; a case that runs into it says so. Nothing leaves this machine. */
#define _GNU_SOURCE
#include <errno.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static const char *name(ssize_t answer) {
    if (answer > 0) return "bytes";
    if (answer == 0) return "end";
    if (errno == ECONNRESET) return "ECONNRESET";
    if (errno == EPIPE) return "EPIPE";
    return strerror(errno);
}

static int wait_for(int fd, short events) {
    struct pollfd one = {fd, events, 0};
    return poll(&one, 1, 2000) == 1;
}

static int play(const char *label, int reset, int after) {
    struct sockaddr_in at;
    socklen_t size = sizeof at;
    int listener = socket(AF_INET, SOCK_STREAM, 0), client = socket(AF_INET, SOCK_STREAM, 0), peer;
    struct linger hard = {1, 0};
    char byte[16] = "request";
    const char *wrote, *got;
    memset(&at, 0, sizeof at);
    at.sin_family = AF_INET;
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(listener, (struct sockaddr *)&at, size) || listen(listener, 1)) return 1;
    if (getsockname(listener, (struct sockaddr *)&at, &size)) return 1;
    if (connect(client, (struct sockaddr *)&at, size)) return 1;
    peer = accept(listener, 0, 0);
    if (peer < 0) return 1;
    if (reset) setsockopt(peer, SOL_SOCKET, SO_LINGER, &hard, sizeof hard);
    if (after) {
        wrote = name(send(client, byte, 7, MSG_NOSIGNAL));
        if (!wait_for(peer, POLLIN) || read(peer, byte, sizeof byte) != 7) return 1;
        close(peer);
    } else {
        close(peer);
        if (!wait_for(client, POLLIN | POLLRDHUP)) return 1; /* the end or the reset has arrived */
        wrote = name(send(client, byte, 7, MSG_NOSIGNAL));
        if (!wait_for(client, POLLIN)) return 1;
        usleep(20000); /* the answer to the write has arrived too */
    }
    if (!wait_for(client, POLLIN)) return 1;
    got = name(read(client, byte, sizeof byte));
    printf("%s | write: %s | read: %s\n", label, wrote, got);
    close(client);
    close(listener);
    return 0;
}

int main(void) {
    int failed = play("closed before the write", 0, 0);
    failed += play("reset before the write", 1, 0);
    failed += play("closed after the request was read", 0, 1);
    failed += play("reset after the request was read", 1, 1);
    printf("%d cases failed\n", failed);
    return failed;
}
