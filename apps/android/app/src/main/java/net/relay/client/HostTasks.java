package net.relay.client;

import java.util.ArrayList;
import java.util.Set;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;

/** Owns asynchronous host calls for one UI lifetime, without owning the VPN worker. */
final class HostTasks {
  @FunctionalInterface
  interface Work {
    Object run() throws Exception;
  }

  private static final int MAX_PENDING = 32;
  private final Executor callback;
  private final Set<Task> pending = ConcurrentHashMap.newKeySet();
  private volatile boolean closed;

  HostTasks(Executor callback) {
    this.callback = callback;
  }

  static ThreadPoolExecutor bounded(int workers, int queue) {
    ThreadPoolExecutor pool = new ThreadPoolExecutor(workers, workers, 30, TimeUnit.SECONDS,
        new ArrayBlockingQueue<>(queue));
    pool.allowCoreThreadTimeOut(true);
    return pool;
  }

  synchronized void submit(ThreadPoolExecutor executor, Work work, Consumer<Object> resolve,
      Consumer<String> reject) {
    if (closed) return;
    if (pending.size() >= MAX_PENDING) {
      deliver(() -> reject.accept("操作队列已满，请稍后重试"));
      return;
    }
    Task task = new Task(executor, work, resolve, reject);
    pending.add(task);
    try {
      executor.execute(task);
    } catch (RejectedExecutionException error) {
      pending.remove(task);
      deliver(() -> reject.accept("操作队列已满，请稍后重试"));
    }
  }

  private void deliver(Runnable result) {
    callback.execute(() -> {
      if (!closed) result.run();
    });
  }

  synchronized void close() {
    closed = true;
    for (Task task : new ArrayList<>(pending)) {
      // Drop queued work, but let an already-started transaction finish. Do
      // not interrupt a native configuration commit or VPN descriptor change.
      task.executor.remove(task);
    }
    pending.clear();
  }

  private final class Task implements Runnable {
    final ThreadPoolExecutor executor;
    final Work work;
    final Consumer<Object> resolve;
    final Consumer<String> reject;

    Task(ThreadPoolExecutor executor, Work work, Consumer<Object> resolve, Consumer<String> reject) {
      this.executor = executor;
      this.work = work;
      this.resolve = resolve;
      this.reject = reject;
    }

    @Override public void run() {
      if (closed) return;
      Object result;
      try {
        result = work.run();
      } catch (Exception error) {
        finish(() -> reject.accept(error.getMessage() != null ? error.getMessage() : error.toString()));
        return;
      }
      finish(() -> resolve.accept(result));
    }

    private void finish(Runnable result) {
      if (closed) return;
      callback.execute(() -> {
        pending.remove(this);
        if (!closed) result.run();
      });
    }
  }
}
