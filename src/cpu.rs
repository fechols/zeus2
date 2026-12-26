//! The x64 player is built for x86-64-v3 throughout, the standard library
//! and SDL included, so on an older CPU it would die of an illegal
//! instruction with nothing said. This is looked at before any of that
//! code runs: an initializer the C runtime calls ahead of `main`, written
//! in assembly so that it holds none of the instructions it checks for.
//!
//! x86-64-v3 is AVX, AVX2, BMI1, BMI2, F16C, FMA, LZCNT, MOVBE and
//! XSAVE with the operating system keeping the YMM registers.

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
mod check {
    // CPUID.1:ECX: FMA (12), MOVBE (22), XSAVE (26), OSXSAVE (27), AVX (28), F16C (29).
    // XCR0: the SSE and AVX states (1, 2).
    // CPUID.7.0:EBX: BMI1 (3), AVX2 (5), BMI2 (8).
    // CPUID.80000001h:ECX: LZCNT (5).
    macro_rules! probe {
        () => {
            "
    mov eax, 1
    cpuid
    and ecx, 0x3c401000
    cmp ecx, 0x3c401000
    jne 2f
    xor ecx, ecx
    xgetbv
    and eax, 6
    cmp eax, 6
    jne 2f
    mov eax, 7
    xor ecx, ecx
    cpuid
    and ebx, 0x128
    cmp ebx, 0x128
    jne 2f
    mov eax, 0x80000001
    cpuid
    test ecx, 0x20
    jz 2f
"
        };
    }

    #[cfg(windows)]
    core::arch::global_asm!(
        ".text",
        ".globl zeus2_cpu_check",
        "zeus2_cpu_check:",
        "    push rbx",
        "    sub rsp, 32",
        probe!(),
        "    add rsp, 32",
        "    pop rbx",
        "    ret",
        "2:",
        "    xor ecx, ecx",
        "    lea rdx, [rip + {text}]",
        "    lea r8, [rip + {title}]",
        "    mov r9d, 0x10",
        "    call MessageBoxA",
        "    mov ecx, 1",
        "    call ExitProcess",
        "    int3",
        text = sym TEXT,
        title = sym TITLE,
    );

    #[cfg(target_os = "linux")]
    core::arch::global_asm!(
        ".text",
        ".globl zeus2_cpu_check",
        "zeus2_cpu_check:",
        "    push rbx",
        probe!(),
        "    pop rbx",
        "    ret",
        "2:",
        "    mov eax, 1",
        "    mov edi, 2",
        "    lea rsi, [rip + {text}]",
        "    mov edx, {len}",
        "    syscall",
        "    mov eax, 231",
        "    mov edi, 1",
        "    syscall",
        "    ud2",
        text = sym TEXT,
        len = const MESSAGE.len() - 1,
    );

    #[cfg(windows)]
    #[link(name = "user32")]
    unsafe extern "system" {}

    const MESSAGE: &str = "Zeus 2 needs a 64-bit processor with AVX2, FMA and BMI2 (x86-64-v3):\nIntel Haswell (2013), AMD Excavator (2015) or later. This one has not.\n\0";
    static TEXT: [u8; MESSAGE.len()] = {
        let mut text = [0; MESSAGE.len()];
        let mut i = 0;
        while i < text.len() {
            text[i] = MESSAGE.as_bytes()[i];
            i += 1;
        }
        text
    };
    #[cfg(windows)]
    static TITLE: [u8; 7] = *b"Zeus 2\0";

    unsafe extern "C" {
        fn zeus2_cpu_check();
    }

    // Ahead of the other initializers (the C++ ones of the shader
    // validator among them), which are x86-64-v3 code too.
    #[used]
    #[cfg_attr(windows, unsafe(link_section = ".CRT$XCB"))]
    #[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array.00001"))]
    static CHECK: unsafe extern "C" fn() = zeus2_cpu_check;
}
