// XPC carries capabilities only. The bounded Rust wire protocol still
// handles frames, input, audio and save requests over one-way pipes.
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>
#import <Security/Security.h>
#include <libproc.h>
#include <stdatomic.h>
#include <xpc/xpc.h>
#include <fcntl.h>
#include <unistd.h>

#define ROOT_ID @"io.github.fechols.zeus2"
enum { SLOTS = 4, MAX_RINGS = 32 };
typedef int (*Worker)(bool, const int *, size_t);
static Worker runWorker;
static BOOL inspecting;
static dispatch_queue_t jobs;
static _Atomic bool started;
static NSString *hostID;

static bool authenticate(xpc_connection_t connection, NSString *identifier) {
    // Fail closed on a mis-signed helper. XPC pins both the peer's signing
    // identifier and its membership in our own team, in each direction.
    SecCodeRef code;
    CFDictionaryRef info = NULL;
    if (SecCodeCopySelf(kSecCSDefaultFlags, &code)) return false;
    OSStatus rc = SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info);
    CFRelease(code);
    if (rc || !info) return false;
    NSDictionary *signing = CFBridgingRelease(info);
    NSDictionary *entitlements = signing[(__bridge NSString *)kSecCodeInfoEntitlementsDict];
    NSString *own = NSBundle.mainBundle.bundleIdentifier;
    if (![own isEqual:ROOT_ID @".cli"] && ![own isEqual:ROOT_ID @".tests"] &&
        ![entitlements[@"com.apple.security.app-sandbox"] isEqual:@YES]) return false;
    xpc_peer_requirement_t requirement =
        xpc_peer_requirement_create_team_identity(identifier.UTF8String, NULL);
    if (!requirement) return false;
    xpc_connection_set_peer_requirement(connection, requirement);
    return true;
}

static void configureVulkan(void) {
    NSString *manifest = [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"vulkan/icd.d/MoltenVK_icd.json"];
    setenv("VK_DRIVER_FILES", manifest.fileSystemRepresentation, 1);
    setenv("VK_LOADER_LAYERS_DISABLE", "~all~", 1);
    unsetenv("VK_INSTANCE_LAYERS");
}

@interface ZeusJob : NSObject
@property (atomic) int status;
@property (atomic) BOOL cancelled;
@property (nonatomic, strong) xpc_connection_t connection;
@end
@implementation ZeusJob
@end

// The caller retains the job until it has drained the session. An XPC
// interruption is terminal. Never replay a cartridge after a crash.
void *zeus_start(const size_t *handles, size_t count, bool inspect, uint64_t limit) {
    @autoreleasepool {
        // A preview may still own the displayed IOSurface while the
        // next game starts. Two distinct launchd services allow that
        // handoff without reusing a process or another game's JIT.
        static _Atomic unsigned turn;
        NSString *suffix = inspect ? @".inspect" :
            ((atomic_fetch_add(&turn, 1) & 1) ? @".next" : @".play");
        NSString *service = [NSBundle.mainBundle.bundleIdentifier stringByAppendingString:suffix];
        if (!service || (inspect ? count != 4 : count != 8 && count != 10)) return NULL;
        xpc_connection_t c = xpc_connection_create(service.UTF8String, NULL);
        if (!c) return NULL;
        if (!authenticate(c, service)) {
            // XPC requires activation even when configuration failed.
            xpc_connection_set_event_handler(c, ^(xpc_object_t event) { (void)event; });
            xpc_connection_cancel(c);
            xpc_connection_activate(c);
            return NULL;
        }
        ZeusJob *job = [ZeusJob new];
        job.connection = c;
        job.status = -1;
        xpc_connection_set_event_handler(c, ^(xpc_object_t event) {
            // The reply handler also gets a terminal error if the peer dies.
            if (xpc_get_type(event) != XPC_TYPE_ERROR) xpc_connection_cancel(c);
        });
        xpc_connection_resume(c);
        xpc_object_t open = xpc_dictionary_create_empty();
        xpc_object_t fds = xpc_array_create_empty();
        for (size_t i = 0; i < count; ++i) xpc_array_set_fd(fds, XPC_ARRAY_APPEND, (int)handles[i]);
        xpc_dictionary_set_value(open, "open", fds);
        xpc_dictionary_set_uint64(open, "limit", limit);
        xpc_connection_send_message_with_reply(c, open, NULL, ^(xpc_object_t reply) {
            int status = 1;
            if (xpc_get_type(reply) == XPC_TYPE_DICTIONARY) {
                xpc_object_t code = xpc_dictionary_get_value(reply, "code");
                if (code && xpc_get_type(code) == XPC_TYPE_INT64 && xpc_int64_get_value(code)==0)
                    status = 0;
            } else if (!job.cancelled && xpc_get_type(reply) == XPC_TYPE_ERROR) {
                fprintf(stderr, "zeus2: %s: %s\n", service.UTF8String,
                    xpc_dictionary_get_string(reply, XPC_ERROR_KEY_DESCRIPTION));
            }
            // The host can be joining an audio or save pipe reader before
            // dropping the job. Release the peer (and all remaining writer
            // references) as soon as its authenticated reply arrives.
            xpc_connection_cancel(c);
            job.status = status;
        });
        return (__bridge_retained void *)job;
    }
}

int zeus_status(void *p) { return ((__bridge ZeusJob *)p).status; }
void zeus_stop(void *p) {
    ZeusJob *job = (__bridge ZeusJob *)p;
    job.cancelled = YES;
    xpc_connection_cancel(job.connection);
}
void zeus_close(void *p) {
    ZeusJob *job = (__bridge_transfer ZeusJob *)p;
    job.cancelled = YES;
    xpc_connection_cancel(job.connection);
}

int zeus_send(void *p, uint64_t generation, const mach_port_t *ports) {
    @autoreleasepool {
        ZeusJob *job = (__bridge ZeusJob *)p;
        if (job.status != -1) return EPIPE;
        xpc_object_t msg = xpc_dictionary_create_empty();
        xpc_object_t images = xpc_array_create_empty();
        for (int i = 0; i < SLOTS; ++i) {
            IOSurfaceRef surface = IOSurfaceLookupFromMachPort(ports[i]);
            if (!surface) return EINVAL;
            xpc_object_t image = IOSurfaceCreateXPCObject(surface);
            CFRelease(surface);
            if (!image) return EINVAL;
            xpc_array_append_value(images, image);
        }
        xpc_dictionary_set_value(msg, "images", images);
        xpc_dictionary_set_uint64(msg, "generation", generation);
        xpc_connection_send_message(job.connection, msg);
        return 0;
    }
}

static dispatch_semaphore_t ready;
static NSMutableArray *rings;

int zeus_receive(uint64_t generation, mach_port_t *out) {
    @autoreleasepool {
        if (!ready || dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 5*NSEC_PER_SEC))) return ETIMEDOUT;
        xpc_object_t message;
        @synchronized (rings) {
            message = rings.firstObject;
            [rings removeObjectAtIndex:0];
        }
        if (generation != xpc_dictionary_get_uint64(message, "generation")) return EINVAL;
        xpc_object_t images = xpc_dictionary_get_array(message, "images");
        if (!images || xpc_array_get_count(images) != SLOTS) return EINVAL;
        for (int i = 0; i < SLOTS; ++i) {
            IOSurfaceRef surface = IOSurfaceLookupFromXPCObject(xpc_array_get_value(images, i));
            out[i] = surface ? IOSurfaceCreateMachPort(surface) : MACH_PORT_NULL;
            if (surface) CFRelease(surface);
            if (!MACH_PORT_VALID(out[i])) {
                while (i) mach_port_deallocate(mach_task_self(),out[--i]);
                return EINVAL;
            }
        }
        return 0;
    }
}

// A watchdog independent of the game loop can stop a blocked runtime.
// launchd owns the service PID. The client never signals a recycled PID.
static void watch(uint64_t limit) {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED,0), ^{
        for (;;) {
            struct rusage_info_v2 info;
            if (proc_pid_rusage(getpid(), RUSAGE_INFO_V2, (rusage_info_t *)&info) ||
                info.ri_phys_footprint > limit) _exit(1);
            usleep(40000);
        }
    });
}

static int execute(xpc_object_t fds) {
    size_t n = xpc_array_get_count(fds);
    if (inspecting ? n != 4 : n != 8 && n != 10) _exit(1);
    int args[10];
    for (size_t i = 0; i < n; i++) {
        args[i] = xpc_array_dup_fd(fds, i);
        if (args[i] < 3) _exit(1);
    }
    if ((fcntl(args[3], F_GETFL) & O_ACCMODE) != O_RDONLY) _exit(1);
    for (int i=0; i<3; ++i) if (dup2(args[i],i) < 0) _exit(1);
    int result = runWorker(inspecting, args+3, n-3);
    fflush(NULL);
    for (size_t i=0; i<n; i++) close(args[i]);
    // A reusable inspector must not retain any client's pipes.
    int nullfd = open("/dev/null",O_RDWR);
    if (nullfd < 0) _exit(1);
    for (int i=0; i<3; ++i) if (dup2(nullfd,i)<0) _exit(1);
    close(nullfd);
    return result;
}

@interface ZeusClient : NSObject
@property (atomic) BOOL active;
@end
@implementation ZeusClient
@end
static void acceptClient(xpc_connection_t peer) {
    if (!authenticate(peer, hostID)) _exit(1);
    ZeusClient *client = [ZeusClient new];
    xpc_connection_set_event_handler(peer, ^(xpc_object_t m) {
        @autoreleasepool {
            if (xpc_get_type(m) == XPC_TYPE_ERROR) {
                if (client.active || !inspecting) _exit(client.active ? 1 : 0);
                return;
            }
            if (xpc_get_type(m) != XPC_TYPE_DICTIONARY) _exit(1);
            xpc_object_t fds = xpc_dictionary_get_array(m, "open");
            if (fds) {
                if (client.active) _exit(1);
                bool first = !atomic_exchange(&started, true);
                if (!first && !inspecting) { xpc_connection_cancel(peer); return; }
                uint64_t limit = xpc_dictionary_get_uint64(m, "limit");
                if (!limit) _exit(1);
                if (first) watch(limit);
                client.active = YES;
                dispatch_async(jobs, ^{
                    @autoreleasepool {
                        xpc_object_t reply = xpc_dictionary_create_reply(m);
                        if (!reply) _exit(1);
                        int result = execute(fds);
                        xpc_dictionary_set_int64(reply,"code",result);
                        client.active = NO;
                        xpc_connection_send_message(peer,reply);
                        // Stay alive for XPC to authenticate the reply. The
                        // host releases the connection after reading it.
                    }
                });
            } else {
                if (inspecting || !client.active) _exit(1);
                @synchronized (rings) {
                    if (rings.count >= MAX_RINGS) _exit(1);
                    [rings addObject:m];
                }
                dispatch_semaphore_signal(ready);
            }
        }
    });
    xpc_connection_resume(peer);
}

// Resolve each role from the code-signed bundle. No command-line option
// can turn the unsandboxed developer host into a cartridge interpreter.
int zeus_role(void) {
    @autoreleasepool {
        NSString *name = NSBundle.mainBundle.bundleIdentifier;
        if (!name) return 0;
        if ([name isEqual:ROOT_ID] || [name isEqual:ROOT_ID @".tests.gui"]) { configureVulkan(); return 1; }
        if ([name isEqual:ROOT_ID @".cli"] || [name isEqual:ROOT_ID @".tests"]) {
            configureVulkan(); return 2;
        }
        if ([name hasSuffix:@".inspect"]) return 3;
        if ([name hasSuffix:@".play"] || [name hasSuffix:@".next"]) return 4;
        return 0;
    }
}

void zeus_service(Worker fn, bool inspect) {
    @autoreleasepool {
        inspecting = inspect;
        runWorker = fn;
        NSString *name = NSBundle.mainBundle.bundleIdentifier;
        hostID = [name substringToIndex:[name rangeOfString:@"." options:NSBackwardsSearch].location];
        if (![hostID isEqual:ROOT_ID] && ![hostID isEqual:ROOT_ID @".cli"] &&
            ![hostID isEqual:ROOT_ID @".tests"] && ![hostID isEqual:ROOT_ID @".tests.gui"]) _exit(1);
        if (!inspect) configureVulkan();
        jobs = dispatch_queue_create("io.github.fechols.zeus2.work",DISPATCH_QUEUE_SERIAL);
        ready = dispatch_semaphore_create(0);
        rings = [NSMutableArray array];
    }
    xpc_main(acceptClient);
}


mach_port_t zeus_surface(uint32_t width, uint32_t height) {
    @autoreleasepool {
        NSDictionary *props = @{
            (__bridge id)kIOSurfaceWidth: @(width), (__bridge id)kIOSurfaceHeight: @(height),
            (__bridge id)kIOSurfaceBytesPerElement: @4, (__bridge id)kIOSurfacePixelFormat: @((uint32_t)'RGBA'),
            (__bridge id)kIOSurfaceBytesPerRow: @(IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, width * 4))
        };
        IOSurfaceRef surface = IOSurfaceCreate((__bridge CFDictionaryRef)props);
        if (!surface) return MACH_PORT_NULL;
        mach_port_t port = IOSurfaceCreateMachPort(surface);
        CFRelease(surface);
        return port;
    }
}
