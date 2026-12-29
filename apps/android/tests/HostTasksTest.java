package net.relay.client;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

public final class HostTasksTest {
  private static void verify(boolean condition, String message) {
    if (!condition) throw new AssertionError(message);
  }

  private static void await(CountDownLatch latch, String message) throws InterruptedException {
    verify(latch.await(2, TimeUnit.SECONDS), message);
  }

  public static void main(String[] args) throws Exception {
    ThreadPoolExecutor io = HostTasks.bounded(1, 1);
    ThreadPoolExecutor serial = HostTasks.bounded(1, 4);
    LinkedBlockingQueue<Runnable> callbacks = new LinkedBlockingQueue<>();
    HostTasks host = new HostTasks(callbacks::add);
    CountDownLatch entered = new CountDownLatch(1), release = new CountDownLatch(1),
        finished = new CountDownLatch(1), vpn = new CountDownLatch(1);
    AtomicBoolean cancelledWork = new AtomicBoolean();
    List<String> results = Collections.synchronizedList(new ArrayList<>());
    try {
      host.submit(io, () -> {
        entered.countDown();
        await(release, "release long IO");
        finished.countDown();
        return "late reply";
      }, value -> results.add(String.valueOf(value)), results::add);
      await(entered, "deferred IO started");
      host.submit(io, () -> {
        cancelledWork.set(true);
        return "queued";
      }, value -> results.add(String.valueOf(value)), results::add);
      host.submit(io, () -> "overflow", value -> results.add(String.valueOf(value)), results::add);
      Runnable rejected = callbacks.poll(2, TimeUnit.SECONDS);
      verify(rejected != null, "bounded queue rejects instead of blocking");
      rejected.run();
      verify(results.get(0).contains("队列已满"), "explicit backpressure");
      host.submit(serial, () -> {
        vpn.countDown();
        return "VPN";
      }, value -> results.add(String.valueOf(value)), results::add);
      await(vpn, "VPN lane must run while deferred IO is blocked");
      Runnable completed = callbacks.poll(2, TimeUnit.SECONDS);
      verify(completed != null, "VPN reply completed independently");
      completed.run();
      verify(results.contains("VPN"), "fresh UI receives VPN result");
      host.close();
      verify(io.getQueue().isEmpty(), "destroy removes queued work");
      release.countDown();
      await(finished, "already-started durable work completes");
      io.shutdown();
      verify(io.awaitTermination(2, TimeUnit.SECONDS), "worker released");
      Runnable late = callbacks.poll(2, TimeUnit.SECONDS);
      if (late != null) late.run();
      verify(!cancelledWork.get(), "queued operation must not run after destruction");
      verify(!results.contains("late reply"), "closed UI must never receive stale completion");
      verify(results.size() == 2, "only live results delivered");
      System.out.println("Android host async isolation, bounded queue and destroyed-UI cancellation passed");
    } finally {
      release.countDown();
      io.shutdownNow();
      serial.shutdownNow();
    }
  }
}
