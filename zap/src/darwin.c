// Keep Darwin signal and Mach structure layouts in the SDK headers.
#include <sys/ucontext.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <stdint.h>
#include <stdbool.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <sys/mman.h>
#include <libkern/OSCacheControl.h>

// A hardened playback process compiles one module. Only this callback
// may populate its executable mapping. Its argument never supplies code
// or addresses, and the staging pages have already been made read-only.
static _Atomic bool playback, published;
static _Thread_local struct {
    void *dst;
    const void *src;
    size_t size;
} pending;

void zap_single_module_process(void) { playback = true; }
int zap_needs_jit(void) { return playback; }

static int publish(void *unused) {
    (void)unused;
    if (!pending.size || atomic_exchange(&published, true)) return -1;
    memcpy(pending.dst, pending.src, pending.size);
    return 0;
}
PTHREAD_JIT_WRITE_ALLOW_CALLBACKS_NP(publish);

void *zap_publish(const void *src, size_t len, size_t size, size_t guard) {
    if (!playback || !len || len > size || guard > (SIZE_MAX - size) / 2) return NULL;
    // Darwin does not allow subranges of MAP_JIT to be protected
    // separately. Keep the entire guard distance as untouched zero-fill:
    // every aligned instruction there is UDF #0 on AArch64. The mapping
    // is never writable outside the one allowlisted callback.
    size_t total = size + 2 * guard;
    char *map = mmap(NULL, total, PROT_READ | PROT_WRITE | PROT_EXEC,
                     MAP_ANON | MAP_PRIVATE | MAP_JIT, -1, 0);
    if (map == MAP_FAILED) return NULL;
    pending.dst = map + guard;
    pending.src = src;
    pending.size = len;
    int status = pthread_jit_write_with_callback_np(publish, NULL);
    memset(&pending, 0, sizeof(pending));
    if (status) {
        munmap(map, total);
        errno = EPERM;
        return NULL;
    }
    sys_icache_invalidate(map + guard, len);
    return map;
}

uint64_t *zap_fault_pc(void *ctx, uintptr_t *vm) {
    arm_thread_state64_t *state = &((ucontext_t *)ctx)->uc_mcontext->__ss;
    *vm = state->__x[20];
    return &state->__pc;
}

// Atomically replace part of the guest reservation with a read-only alias.
int zap_remap(void *dst, const void *src, size_t bytes) {
    mach_vm_address_t address = (uintptr_t)dst;
    vm_prot_t cur, max;
    return mach_vm_remap(mach_task_self(), &address, bytes, 0,
        VM_FLAGS_FIXED | VM_FLAGS_OVERWRITE, mach_task_self(), (uintptr_t)src,
        FALSE, &cur, &max, VM_INHERIT_NONE);
}

int zap_protection(uintptr_t at) {
    mach_vm_address_t base = at;
    mach_vm_size_t size;
    vm_region_basic_info_data_64_t info;
    mach_msg_type_number_t count = VM_REGION_BASIC_INFO_COUNT_64;
    mach_port_t name = MACH_PORT_NULL;
    kern_return_t err = mach_vm_region(mach_task_self(), &base, &size, VM_REGION_BASIC_INFO_64,
        (vm_region_info_t)&info, &count, &name);
    if (name) mach_port_deallocate(mach_task_self(), name);
    return err == KERN_SUCCESS && base <= at ? info.protection : 0;
}
