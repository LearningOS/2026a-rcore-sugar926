# lab3 实验报告

## 一、实现功能总结

在 ch5 进程框架下迁移了 `sys_get_time`、`sys_mmap`、`sys_munmap`：通过用户页表检查权限并支持跨页写入，匿名映射支持页对齐、权限校验、冲突检测及物理页回收。新增 `sys_spawn` 系统调用，直接为新程序创建独立地址空间的子进程而不复制父进程地址空间。将调度器改为 stride 调度：为每个进程维护 priority、pass 与 stride，每次调度选取 stride 最小者并累加其 pass；实现 `sys_set_priority` 校验优先级并更新 pass。官方检查器 15 项测试全部通过。

## 二、问答作业

### 1. 8 位无符号 stride 的溢出现象

不会轮到 p1。p2 执行一个时间片后 `stride = 250 + 10 = 260`，用 8 位无符号数存储时回绕为 `260 mod 256 = 4`。此时按普通无符号比较，`4 < 255`，调度器会误认为 p2 仍然最小，从而再次选择 p2，而不是理论上应选的 p1。这说明直接用无符号大小比较会在 stride 溢出时产生错误的大小关系，需要采用考虑溢出的比较器。

### 2. 为什么 `STRIDE_MAX - STRIDE_MIN <= BigStride / 2`

设 `BigStride = B`，`pass_i = B / priority_i`。由于 `priority_i >= 2`，有 `pass_i <= B/2`。初始时所有进程 stride 均为 0，范围差为 0。假设某次调度前所有就绪进程的 stride 落在 `[min, min + B/2]` 内：调度器选择 stride 最小的进程 P，P 执行后 `stride_P += pass_P <= min + B/2`；其他进程的 stride 不变且都 `>= min`。因此调度后所有 stride 仍落在 `[min, min+B/2]` 内，新的最大值与最小值之差不超过 `B/2`。由归纳法可知任意时刻若忽略溢出，stride 的极差都不超过 `BigStride/2`。

### 3. 考虑溢出的 `Stride` 比较器

设 stride 在 `[0, B)` 内按模 `B` 计数。对两个不相等的 stride，若直接差值小于 `B/2`，则普通大小关系成立；若差值超过 `B/2`，说明较小者是回绕后的值，应视为较大。按题目 8 位示例（`B=255`，阈值为 `B/2`）：

- `125` 与 `255` 的差为 `130 > 127`，回绕后应判断 `125 < 255` 为 **false**；
- `129` 与 `255` 的差为 `126 < 127`，判断 `129 < 255` 为 **true**。

对应的 `PartialOrd` 实现为：

```rust
use core::cmp::Ordering;

const BIG_STRIDE: u64 = 1 << 20; // 可替换为 8 位示例中的 255

struct Stride(u64);

impl PartialOrd for Stride {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self.0 == other.0 {
            return Some(Ordering::Equal);
        }
        if self.0 > other.0 {
            if self.0 - other.0 < BIG_STRIDE / 2 {
                Some(Ordering::Greater)
            } else {
                Some(Ordering::Less)
            }
        } else if other.0 - self.0 < BIG_STRIDE / 2 {
            Some(Ordering::Less)
        } else {
            Some(Ordering::Greater)
        }
    }
}

impl PartialEq for Stride {
    fn eq(&self, other: &Self) -> bool {
        false
    }
}
```

（比较关键是差值与 `BigStride/2` 比较：差值小于半数说明未回绕，按普通大小判断；否则大小关系反转。）

## 三、荣誉准则

1. 在完成本次实验的过程（含此前学习的过程）中，我曾分别与 **以下各位** 就（与本次实验相关的）以下方面做过交流，还在代码中对应的位置以注释形式记录了具体的交流对象及内容：

   > 本次实验未与同学、老师或其他人员进行交流，独立完成代码与文档。

2. 此外，我也参考了 **以下资料**，还在代码中对应的位置以注释形式记录了具体的参考来源及内容：

   > 参考了 rCore-Tutorial-Guide、rCore-Tutorial-Book-v3、课程仓库官方源码与测试程序，并使用 AI 编程助手（WorkBuddy）辅助代码实现与报告整理；未复制他人实验代码。

3. 我独立完成了本次实验除以上方面之外的所有工作，包括代码与文档。我清楚地知道，从以上方面获得的信息在一定程度上降低了实验难度，可能会影响起评分。

4. 我从未使用过他人的代码，不管是原封不动地复制，还是经过了某些等价转换。我未曾也不会向他人（含此后各届同学）复制或公开我的实验代码，我有义务妥善保管好它们。我提交至本实验的评测系统的代码，均无意于破坏或妨碍任何计算机系统的正常运转。我清楚地知道，以上情况均为本课程纪律所禁止，若违反，对应的实验成绩将按“-100”分计。
