// Keep ABI-sensitive Mach message layouts and process setup in the SDK.
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <spawn.h>
#include <libproc.h>
#include <errno.h>

mach_port_t zeus_surface(uint32_t width, uint32_t height) {
    @autoreleasepool {
        NSDictionary *props = @{
            (id)kIOSurfaceWidth: @(width), (id)kIOSurfaceHeight: @(height),
            (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfacePixelFormat: @((uint32_t)'RGBA'),
            (id)kIOSurfaceBytesPerRow: @(IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, width * 4))
        };
        IOSurfaceRef surface = IOSurfaceCreate((CFDictionaryRef)props);
        if (!surface) return MACH_PORT_NULL;
        mach_port_t port = IOSurfaceCreateMachPort(surface);
        CFRelease(surface);
        return port;
    }
}

// No post-fork work in a multithreaded Cocoa process. Even an inherited
// descriptor with CLOEXEC cleared by the caller is closed unless listed.
int zeus_spawn(pid_t *pid, const char *path, char **argv, char **env,
               const size_t *handles, size_t count) {
    posix_spawnattr_t attr;
    posix_spawn_file_actions_t actions;
    int err = posix_spawnattr_init(&attr);
    if (err) return err;
    err = posix_spawn_file_actions_init(&actions);
    if (!err) {
        err = posix_spawnattr_setflags(&attr, POSIX_SPAWN_CLOEXEC_DEFAULT);
        // Support pre-26 SDKs and deployment targets.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        if (!err) err = posix_spawn_file_actions_addchdir_np(&actions, "/");
#pragma clang diagnostic pop
        for (size_t i = 0; !err && i < count; ++i) {
            int fd = (int)handles[i];
            err = i < 3 ? posix_spawn_file_actions_adddup2(&actions, fd, (int)i)
                        : posix_spawn_file_actions_addinherit_np(&actions, fd);
        }
        if (!err) err = posix_spawn(pid, path, &actions, &attr, argv, env);
        posix_spawn_file_actions_destroy(&actions);
    }
    posix_spawnattr_destroy(&attr);
    return err;
}

uint64_t zeus_footprint(pid_t pid) {
    struct rusage_info_v2 info;
    if (proc_pid_rusage(pid, RUSAGE_INFO_V2, (rusage_info_t *)&info)) return UINT64_MAX;
    return info.ri_phys_footprint;
}

// A random, single-use rendezvous. Only the newly spawned worker can
// register its delivery endpoint. The endpoint accepts grants from the
// parent only. Neither party exchanges task ports.
mach_port_t zeus_listen(const char *name) {
    mach_port_t listener = MACH_PORT_NULL;
    if (bootstrap_check_in(bootstrap_port, name, &listener)) return MACH_PORT_NULL;
    return listener;
}

void zeus_close_port(mach_port_t port, bool receiver) {
    if (receiver) mach_port_mod_refs(mach_task_self(), port, MACH_PORT_RIGHT_RECEIVE, -1);
    else mach_port_deallocate(mach_task_self(), port);
}

enum { HELLO = 710, GRANT = 711, SLOTS = 4 };
typedef struct {
    mach_msg_header_t header;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t rights[SLOTS];
    uint64_t generation;
} Packet;

static int transmit(mach_port_t dst, mach_msg_id_t id, uint64_t generation,
                    const mach_port_t *rights, int n) {
    Packet msg = {0};
    msg.header.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0) | MACH_MSGH_BITS_COMPLEX;
    msg.header.msgh_remote_port = dst;
    msg.header.msgh_id = id;
    msg.body.msgh_descriptor_count = n;
    msg.generation = generation;
    for (int i = 0; i < n; i++) {
        msg.rights[i].type = MACH_MSG_PORT_DESCRIPTOR;
        msg.rights[i].disposition = id == HELLO ? MACH_MSG_TYPE_MAKE_SEND : MACH_MSG_TYPE_COPY_SEND;
        msg.rights[i].name = rights[i];
    }
    return mach_msg(&msg.header, MACH_SEND_MSG | MACH_SEND_TIMEOUT, sizeof(msg), 0,
                    MACH_PORT_NULL, 250, MACH_PORT_NULL);
}

static int receive_ports(mach_port_t src, pid_t sender, mach_msg_id_t id,
                         uint64_t generation, mach_port_t *ports, int n) {
    struct { Packet msg; mach_msg_audit_trailer_t trailer; } buffer = {0};
    Packet *msg = &buffer.msg;
    int err = mach_msg(&msg->header, MACH_RCV_MSG | MACH_RCV_TIMEOUT |
        MACH_RCV_TRAILER_TYPE(MACH_MSG_TRAILER_FORMAT_0) |
        MACH_RCV_TRAILER_ELEMENTS(MACH_RCV_TRAILER_AUDIT), 0, sizeof(buffer), src,
        id == HELLO ? 5000 : 0, MACH_PORT_NULL);
    if (err) return err;
    if (msg->header.msgh_size != sizeof(Packet) || msg->header.msgh_id != id ||
        !(msg->header.msgh_bits & MACH_MSGH_BITS_COMPLEX) || msg->header.msgh_remote_port ||
        msg->body.msgh_descriptor_count != (unsigned)n || msg->generation != generation ||
        buffer.trailer.msgh_trailer_size < sizeof(buffer.trailer) ||
        (pid_t)buffer.trailer.msgh_audit.val[5] != sender) goto invalid;
    for (int i = 0; i < n; i++) {
        if (msg->rights[i].type != MACH_MSG_PORT_DESCRIPTOR ||
            msg->rights[i].disposition != MACH_MSG_TYPE_PORT_SEND ||
            !MACH_PORT_VALID(msg->rights[i].name)) goto invalid;
        ports[i] = msg->rights[i].name;
    }
    return 0;
invalid:
    mach_msg_destroy(&msg->header);
    return EINVAL;
}

mach_port_t zeus_connect(const char *name) {
    mach_port_t server, port = MACH_PORT_NULL;
    if (bootstrap_look_up(bootstrap_port, name, &server)) return MACH_PORT_NULL;
    if (!mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port) &&
        transmit(server, HELLO, 0, &port, 1)) {
        zeus_close_port(port, true);
        port = MACH_PORT_NULL;
    }
    zeus_close_port(server, false);
    return port;
}

int zeus_accept(mach_port_t src, pid_t pid, mach_port_t *client) {
    return receive_ports(src, pid, HELLO, 0, client, 1);
}

int zeus_send(mach_port_t dst, uint64_t generation, const mach_port_t *ports) {
    return transmit(dst, GRANT, generation, ports, SLOTS);
}

int zeus_receive(mach_port_t src, pid_t pid, uint64_t generation, mach_port_t *ports) {
    return receive_ports(src, pid, GRANT, generation, ports, SLOTS);
}
