# lab1 实验报告

## 一、实现功能总结

本次实验在 ch3 框架上实现了 `sys_trace` 系统调用，并在内核系统调用入口为每个任务维护独立的系统调用计数。`sys_trace` 按 `trace_request` 分别支持读取用户地址单字节、向用户地址写入单字节，以及查询当前任务对指定系统调用（含本次查询调用自身）的累计次数，非法请求返回 -1。修改涉及 `config`、`task`、`syscall` 三个模块，官方检查器 7 项测例全部通过。

## 二、问答作业

### 1. U 态执行特权操作的行为

在 QEMU 8.2.2、仓库自带 RustSBI 0.4.1 环境下运行三个 bad 测例，观察结果如下：

- `ch2b_bad_address`：在 U 态向地址 `0x0` 写入数据，触发访存异常（`StoreFault`/`StorePageFault` 处理分支）。内核输出：
  `[kernel] PageFault in application, bad addr = 0x0, bad instruction = 0x804003a4, kernel killed it.`
  随后终止当前任务。
- `ch2b_bad_instructions`：在 U 态执行 `sret` 指令，触发非法指令异常。内核输出：
  `[kernel] IllegalInstruction in application, kernel killed it.`
- `ch2b_bad_register`：在 U 态用 `csrr` 读取 S 态控制状态寄存器 `sstatus`，同样触发非法指令异常，内核输出与上一条相同并终止当前任务。

三个测例均未出现 `FAIL: T.T`，说明 U 态无法执行 S 态特权指令或访问 S 态寄存器，异常会被内核捕获并终止越权任务。

### 2. `trap.S` 中 `__alltraps` 与 `__restore` 分析

1. **刚进入 `__restore` 时的 `sp` 及两种使用情景**
   `sp` 指向当前任务内核栈上的 `TrapContext`（`KERNEL_STACK[app].push_context` 构造的初始上下文，或 `__alltraps` 在栈顶分配的 34 个 8 字节槽位）。

   两种情景：
   - 任务首次运行：`TaskContext::goto_restore` 将 `ra` 设为 `__restore`、`sp` 设为初始 `TrapContext` 地址，`__switch` 恢复后经 `ret` 进入 `__restore`；
   - 从 Trap 返回：`__alltraps` 保存现场并调用 `trap_handler`，处理完成后顺序落入紧随其后的 `__restore`，恢复现场并返回 U 态。

2. **L43–L48 特殊处理的寄存器及其意义**
   - `sstatus`：保存陷入前的状态，其中 `SPP` 决定 `sret` 返回的特权级（此处为 U 态），`SPIE` 决定返回后是否开启中断；恢复它才能以正确特权级与中断状态回到用户态。
   - `sepc`：保存陷入时的用户 PC。`sret` 会跳转到 `sepc`，因此必须恢复为下一条要执行的用户指令地址（系统调用处理中已对 `sepc` 加 4）。
   - `sscratch`：恢复为用户栈指针 `sp`，供随后 `csrrw sp, sscratch, sp` 交换，使 `sret` 后 `sp` 指向用户栈，同时把内核栈顶保存回 `sscratch` 供下次陷入使用。

3. **为何跳过 `x2` 和 `x4`**
   `x2` 是 `sp`：恢复阶段仍需用当前 `sp` 访问 `TrapContext`，不能提前覆盖；用户 `sp` 通过 `sscratch` 与最后的 `csrrw` 交换恢复。`x4` 是 `tp`，本实验的用户程序与内核均不使用线程指针，`TrapContext` 也未保存它，因此跳过。

4. **L60 `csrrw sp, sscratch, sp` 执行后 `sp` 与 `sscratch` 的意义**
   执行前 `sp` 为释放 `TrapContext` 后的内核栈顶，`sscratch` 为用户栈指针；交换后 `sp` 为用户栈指针（供 `sret` 返回用户态使用），`sscratch` 为内核栈顶（下次从 U 态陷入时由 `__alltraps` 的首条 `csrrw` 换回 `sp`）。

5. **`__restore` 中发生状态切换的指令**
   是 `sret`。它根据 `sstatus.SPP`（此处为 User）将特权级切换为 U 态，将 `pc` 设为 `sepc`，并按 `SPIE` 恢复中断使能，从而进入用户态执行。

6. **L13 `csrrw sp, sscratch, sp` 执行后 `sp` 与 `sscratch` 的意义**
   陷入前 U 态下 `sscratch` 保存内核栈顶；执行后 `sp` 变为内核栈顶（随后减 `34*8` 分配 `TrapContext`），`sscratch` 变为用户栈指针（以便保存到上下文的 `x[2]`）。

7. **从 U 态进入 S 态的指令**
   系统调用场景下由 `ecall` 指令主动触发环境调用异常，CPU 切换到 S 态并从 `stvec` 进入 `__alltraps`；一般地，各种同步异常或中断也会使 CPU 从 U 态陷入 S 态。

## 三、荣誉准则

> 提交前须由本人按实际情况填写以下两项；以下保留课程模板原文。

1. 在完成本次实验的过程（含此前学习的过程）中，我曾分别与 **以下各位** 就（与本次实验相关的）以下方面做过交流，还在代码中对应的位置以注释形式记录了具体的交流对象及内容：

   > 本次实验未与同学、老师或其他人员进行交流，独立完成代码与文档。

2. 此外，我也参考了 **以下资料**，还在代码中对应的位置以注释形式记录了具体的参考来源及内容：

   > 参考了 rCore-Tutorial-Guide、rCore-Tutorial-Book-v3、课程仓库官方源码与测试程序，并使用 AI 编程助手（WorkBuddy）辅助代码实现与报告整理；未复制他人实验代码。

3. 我独立完成了本次实验除以上方面之外的所有工作，包括代码与文档。我清楚地知道，从以上方面获得的信息在一定程度上降低了实验难度，可能会影响起评分。

4. 我从未使用过他人的代码，不管是原封不动地复制，还是经过了某些等价转换。我未曾也不会向他人（含此后各届同学）复制或公开我的实验代码，我有义务妥善保管好它们。我提交至本实验的评测系统的代码，均无意于破坏或妨碍任何计算机系统的正常运转。我清楚地知道，以上情况均为本课程纪律所禁止，若违反，对应的实验成绩将按“-100”分计。
