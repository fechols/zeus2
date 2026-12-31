// Keep Darwin signal and Mach structure layouts in the SDK headers.
#include <sys/ucontext.h>
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <stdint.h>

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
