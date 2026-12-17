// SPDX-License-Identifier: GPL-2.0
/* Only loaded by the VM test. Interrupt the loading thread on its pinned CPU. */
#include <linux/module.h>
#include <linux/timer.h>
#include <linux/sched.h>
#include <asm/fpu/api.h>

static struct timer_list timer;
static pid_t target;
static unsigned int hits;
module_param(hits, uint, 0444);

static void exercise_fpu(struct timer_list *unused)
{
	if (current->pid == target && in_serving_softirq() && irq_fpu_usable()) {
		kernel_fpu_begin();
		kernel_fpu_end();
		WRITE_ONCE(hits, hits + 1);
	}
	mod_timer(&timer, jiffies + 1);
}

static int __init start_test(void)
{
	target = current->pid;
	timer_setup(&timer, exercise_fpu, TIMER_PINNED);
	mod_timer(&timer, jiffies + 1);
	return 0;
}

static void __exit stop_test(void)
{
	timer_shutdown_sync(&timer);
}
module_init(start_test);
module_exit(stop_test);
MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("Guest-only Artitux softirq FPU return test");
